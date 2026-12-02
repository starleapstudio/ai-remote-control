package httpapi

import (
	"net/http"
	"strings"

	"github.com/starleapstudio/ai-remote-control/server/internal/apierr"
	"github.com/starleapstudio/ai-remote-control/server/internal/device"
)

func (s *Server) handleHeartbeat(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		writeErr(w, r, apierr.InvalidRequest("method not allowed"))
		return
	}
	claims := claimsFrom(r.Context())
	var req device.HeartbeatRequest
	if err := decodeJSON(r, &req); err != nil {
		writeErr(w, r, apierr.InvalidRequest("invalid json"))
		return
	}
	if req.ClientType == "" && claims.ClientType != "" {
		req.ClientType = claims.ClientType
	}
	if err := s.devices.Heartbeat(claims.UserID, req); err != nil {
		writeErr(w, r, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]string{"status": "online"})
}

func (s *Server) handleListDevices(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodGet {
		writeErr(w, r, apierr.InvalidRequest("method not allowed"))
		return
	}
	claims := claimsFrom(r.Context())
	list, err := s.devices.List(claims.UserID)
	if err != nil {
		writeErr(w, r, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"devices": list})
}

func (s *Server) handleDeviceSubroutes(w http.ResponseWriter, r *http.Request) {
	// /api/v1/devices/{id}/presence
	path := strings.TrimPrefix(r.URL.Path, "/api/v1/devices/")
	parts := strings.Split(strings.Trim(path, "/"), "/")
	if len(parts) == 2 && parts[1] == "presence" {
		s.handlePresence(w, r, parts[0])
		return
	}
	writeErr(w, r, apierr.NotFound("route not found"))
}

func (s *Server) handlePresence(w http.ResponseWriter, r *http.Request, targetID string) {
	if r.Method != http.MethodGet {
		writeErr(w, r, apierr.InvalidRequest("method not allowed"))
		return
	}
	claims := claimsFrom(r.Context())
	resp, err := s.devices.Presence(claims.UserID, claims.DeviceID, targetID)
	if err != nil {
		writeErr(w, r, err)
		return
	}
	writeJSON(w, http.StatusOK, resp)
}

func (s *Server) handleValidateTicket(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		writeErr(w, r, apierr.InvalidRequest("method not allowed"))
		return
	}
	var req struct {
		SessionTicket string `json:"session_ticket"`
	}
	if err := decodeJSON(r, &req); err != nil {
		writeErr(w, r, apierr.InvalidRequest("invalid json"))
		return
	}
	claims, err := s.tickets.Validate(req.SessionTicket)
	if err != nil {
		writeErr(w, r, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{
		"session_id":     claims.SessionID,
		"user_id":        claims.UserID,
		"from_device_id": claims.FromDeviceID,
		"to_device_id":   claims.ToDeviceID,
		"nonce":          claims.Nonce,
	})
}
