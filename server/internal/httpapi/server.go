package httpapi

import (
	"encoding/json"
	"net/http"

	"github.com/starleapstudio/ai-remote-control/server/internal/auth"
	"github.com/starleapstudio/ai-remote-control/server/internal/config"
	"github.com/starleapstudio/ai-remote-control/server/internal/device"
	"github.com/starleapstudio/ai-remote-control/server/internal/health"
	"github.com/starleapstudio/ai-remote-control/server/internal/signaling"
	"github.com/starleapstudio/ai-remote-control/server/internal/ticket"
)

type Server struct {
	cfg     config.Config
	auth    *auth.Service
	devices *device.Service
	tickets *ticket.Service
	hub     *signaling.Hub
}

func New(cfg config.Config, authSvc *auth.Service, deviceSvc *device.Service, ticketSvc *ticket.Service) *Server {
	return &Server{
		cfg:     cfg,
		auth:    authSvc,
		devices: deviceSvc,
		tickets: ticketSvc,
		hub:     signaling.NewHub(),
	}
}

func (s *Server) Handler() http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc("/healthz", health.HandleHealthz)
	mux.HandleFunc("/api/v1/auth/register", s.handleRegister)
	mux.HandleFunc("/api/v1/auth/login", s.handleLogin)
	mux.HandleFunc("/api/v1/auth/refresh", s.handleRefresh)
	mux.HandleFunc("/api/v1/auth/change-password", s.requireAuth(s.handleChangePassword))
	mux.HandleFunc("/api/v1/devices/heartbeat", s.requireAuth(s.handleHeartbeat))
	mux.HandleFunc("/api/v1/devices", s.requireAuth(s.handleListDevices))
	mux.HandleFunc("/api/v1/devices/", s.requireAuth(s.handleDeviceSubroutes))
	mux.HandleFunc("/api/v1/tickets/validate", s.requireAuth(s.handleValidateTicket))
	mux.HandleFunc("/api/v1/signaling", s.handleSignaling)
	return withTraceID(mux)
}

func decodeJSON(r *http.Request, dst any) error {
	dec := json.NewDecoder(r.Body)
	dec.DisallowUnknownFields()
	return dec.Decode(dst)
}
