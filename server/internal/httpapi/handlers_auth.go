package httpapi

import (
	"net/http"

	"github.com/starleapstudio/ai-remote-control/server/internal/apierr"
)

func (s *Server) handleRegister(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		writeErr(w, r, apierr.InvalidRequest("method not allowed"))
		return
	}
	var req struct {
		Username string `json:"username"`
		Password string `json:"password"`
	}
	if err := decodeJSON(r, &req); err != nil {
		writeErr(w, r, apierr.InvalidRequest("invalid json"))
		return
	}
	pair, err := s.auth.Register(req.Username, req.Password)
	if err != nil {
		writeErr(w, r, err)
		return
	}
	writeJSON(w, http.StatusCreated, pair)
}

func (s *Server) handleLogin(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		writeErr(w, r, apierr.InvalidRequest("method not allowed"))
		return
	}
	var req struct {
		Username   string `json:"username"`
		Password   string `json:"password"`
		DeviceID   string `json:"device_id"`
		ClientType string `json:"client_type"`
	}
	if err := decodeJSON(r, &req); err != nil {
		writeErr(w, r, apierr.InvalidRequest("invalid json"))
		return
	}
	pair, err := s.auth.Login(req.Username, req.Password, req.DeviceID, req.ClientType)
	if err != nil {
		writeErr(w, r, err)
		return
	}
	writeJSON(w, http.StatusOK, pair)
}

func (s *Server) handleRefresh(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		writeErr(w, r, apierr.InvalidRequest("method not allowed"))
		return
	}
	var req struct {
		RefreshToken string `json:"refresh_token"`
	}
	if err := decodeJSON(r, &req); err != nil {
		writeErr(w, r, apierr.InvalidRequest("invalid json"))
		return
	}
	pair, err := s.auth.Refresh(req.RefreshToken)
	if err != nil {
		writeErr(w, r, err)
		return
	}
	writeJSON(w, http.StatusOK, pair)
}

func (s *Server) handleChangePassword(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		writeErr(w, r, apierr.InvalidRequest("method not allowed"))
		return
	}
	claims := claimsFrom(r.Context())
	var req struct {
		OldPassword string `json:"old_password"`
		NewPassword string `json:"new_password"`
	}
	if err := decodeJSON(r, &req); err != nil {
		writeErr(w, r, apierr.InvalidRequest("invalid json"))
		return
	}
	if err := s.auth.ChangePassword(claims.UserID, req.OldPassword, req.NewPassword); err != nil {
		writeErr(w, r, err)
		return
	}
	w.WriteHeader(http.StatusNoContent)
}
