package signaling

import (
	"encoding/json"
	"log"
	"sync"
	"time"

	"github.com/gorilla/websocket"
)

type Client struct {
	DeviceID string
	UserID   string
	Conn     *websocket.Conn
	Send     chan []byte
}

type Hub struct {
	mu      sync.RWMutex
	clients map[string]*Client // device_id -> client
}

func NewHub() *Hub {
	return &Hub{clients: make(map[string]*Client)}
}

func (h *Hub) Register(c *Client) {
	h.mu.Lock()
	defer h.mu.Unlock()
	if old, ok := h.clients[c.DeviceID]; ok {
		close(old.Send)
		_ = old.Conn.Close()
	}
	h.clients[c.DeviceID] = c
	log.Printf("signaling register device=%s user=%s", c.DeviceID, c.UserID)
}

func (h *Hub) Unregister(deviceID string) {
	h.mu.Lock()
	defer h.mu.Unlock()
	if c, ok := h.clients[deviceID]; ok {
		delete(h.clients, deviceID)
		close(c.Send)
		log.Printf("signaling unregister device=%s", deviceID)
	}
}

func (h *Hub) Forward(fromDeviceID string, raw []byte) {
	var envelope struct {
		Type         string `json:"type"`
		SessionID    string `json:"session_id"`
		ToDeviceID   string `json:"to_device_id"`
		FromDeviceID string `json:"from_device_id"`
		Seq          uint64 `json:"seq"`
	}
	if err := json.Unmarshal(raw, &envelope); err != nil {
		return
	}
	if envelope.FromDeviceID == "" {
		envelope.FromDeviceID = fromDeviceID
	}
	if envelope.ToDeviceID == "" {
		return
	}

	h.mu.RLock()
	target, ok := h.clients[envelope.ToDeviceID]
	h.mu.RUnlock()
	if !ok {
		fail, _ := json.Marshal(map[string]any{
			"type":           "conn_state",
			"session_id":     envelope.SessionID,
			"seq":            envelope.Seq + 1,
			"timestamp_ms":   time.Now().UnixMilli(),
			"state":          "failed",
			"error_code":     "peer_offline",
			"from_device_id": fromDeviceID,
			"to_device_id":   envelope.ToDeviceID,
		})
		h.deliver(fromDeviceID, fail)
		return
	}
	h.deliverLocked(target, raw)
}

func (h *Hub) deliver(deviceID string, raw []byte) {
	h.mu.RLock()
	c, ok := h.clients[deviceID]
	h.mu.RUnlock()
	if !ok {
		return
	}
	h.deliverLocked(c, raw)
}

func (h *Hub) deliverLocked(c *Client, raw []byte) {
	select {
	case c.Send <- raw:
	default:
		log.Printf("signaling drop message device=%s", c.DeviceID)
	}
}
