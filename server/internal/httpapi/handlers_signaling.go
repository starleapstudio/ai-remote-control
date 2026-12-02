package httpapi

import (
	"encoding/json"
	"net/http"
	"time"

	"github.com/gorilla/websocket"
	"github.com/starleapstudio/ai-remote-control/server/internal/apierr"
	"github.com/starleapstudio/ai-remote-control/server/internal/auth"
	"github.com/starleapstudio/ai-remote-control/server/internal/signaling"
)

var upgrader = websocket.Upgrader{
	CheckOrigin:     func(r *http.Request) bool { return true },
	ReadBufferSize:  4096,
	WriteBufferSize: 4096,
}

func (s *Server) handleSignaling(w http.ResponseWriter, r *http.Request) {
	token := r.URL.Query().Get("access_token")
	if token == "" {
		h := r.Header.Get("Authorization")
		if len(h) > 7 && h[:7] == "Bearer " {
			token = h[7:]
		}
	}
	if token == "" {
		writeErr(w, r, apierr.Unauthorized("missing access_token"))
		return
	}
	claims, err := auth.ParseAccessToken(s.cfg.JWTSecret, token)
	if err != nil {
		writeErr(w, r, apierr.Unauthorized("access_token invalid"))
		return
	}
	deviceID := r.URL.Query().Get("device_id")
	if deviceID == "" {
		deviceID = claims.DeviceID
	}
	if deviceID == "" {
		writeErr(w, r, apierr.InvalidRequest("device_id required"))
		return
	}

	conn, err := upgrader.Upgrade(w, r, nil)
	if err != nil {
		return
	}
	client := &signaling.Client{
		DeviceID: deviceID,
		UserID:   claims.UserID,
		Conn:     conn,
		Send:     make(chan []byte, 64),
	}
	s.hub.Register(client)

	go s.writePump(client)
	s.readPump(client)
}

func (s *Server) writePump(c *signaling.Client) {
	ticker := time.NewTicker(30 * time.Second)
	defer func() {
		ticker.Stop()
		_ = c.Conn.Close()
	}()
	for {
		select {
		case msg, ok := <-c.Send:
			if !ok {
				_ = c.Conn.WriteMessage(websocket.CloseMessage, []byte{})
				return
			}
			_ = c.Conn.SetWriteDeadline(time.Now().Add(10 * time.Second))
			if err := c.Conn.WriteMessage(websocket.TextMessage, msg); err != nil {
				return
			}
		case <-ticker.C:
			_ = c.Conn.SetWriteDeadline(time.Now().Add(10 * time.Second))
			if err := c.Conn.WriteMessage(websocket.PingMessage, nil); err != nil {
				return
			}
		}
	}
}

func (s *Server) readPump(c *signaling.Client) {
	defer func() {
		s.hub.Unregister(c.DeviceID)
		_ = c.Conn.Close()
	}()
	c.Conn.SetReadLimit(1 << 20)
	_ = c.Conn.SetReadDeadline(time.Now().Add(60 * time.Second))
	c.Conn.SetPongHandler(func(string) error {
		_ = c.Conn.SetReadDeadline(time.Now().Add(60 * time.Second))
		return nil
	})
	for {
		_, data, err := c.Conn.ReadMessage()
		if err != nil {
			return
		}
		s.handleSignalMessage(c, data)
	}
}

func (s *Server) handleSignalMessage(c *signaling.Client, data []byte) {
	var envelope struct {
		Type          string `json:"type"`
		SessionID     string `json:"session_id"`
		SessionTicket string `json:"session_ticket"`
		FromDeviceID  string `json:"from_device_id"`
		ToDeviceID    string `json:"to_device_id"`
	}
	if err := json.Unmarshal(data, &envelope); err != nil {
		return
	}
	if envelope.Type == "conn_offer" {
		if envelope.SessionTicket == "" {
			s.sendFailed(c, envelope.SessionID, "ticket_invalid")
			return
		}
		claims, err := s.tickets.TryConsume(envelope.SessionTicket)
		if err != nil {
			code := "ticket_invalid"
			if ae, ok := err.(*apierr.Error); ok {
				code = ae.Code
			}
			s.sendFailed(c, envelope.SessionID, code)
			return
		}
		if claims.UserID != c.UserID {
			s.sendFailed(c, envelope.SessionID, "forbidden")
			return
		}
	}
	// Ensure from_device_id is the authenticated device.
	var patched map[string]any
	if err := json.Unmarshal(data, &patched); err == nil {
		patched["from_device_id"] = c.DeviceID
		if b, err := json.Marshal(patched); err == nil {
			data = b
		}
	}
	s.hub.Forward(c.DeviceID, data)
}

func (s *Server) sendFailed(c *signaling.Client, sessionID, code string) {
	msg, _ := json.Marshal(map[string]any{
		"type":         "conn_state",
		"session_id":   sessionID,
		"seq":          0,
		"timestamp_ms": time.Now().UnixMilli(),
		"state":        "failed",
		"error_code":   code,
	})
	select {
	case c.Send <- msg:
	default:
	}
}
