package device

import (
	"encoding/json"
	"errors"
	"time"

	"github.com/starleapstudio/ai-remote-control/server/internal/apierr"
	"github.com/starleapstudio/ai-remote-control/server/internal/config"
	"github.com/starleapstudio/ai-remote-control/server/internal/store"
	"github.com/starleapstudio/ai-remote-control/server/internal/ticket"
)

type Service struct {
	store  *store.SQLite
	cfg    config.Config
	ticket *ticket.Service
}

func NewService(st *store.SQLite, cfg config.Config, tickets *ticket.Service) *Service {
	return &Service{store: st, cfg: cfg, ticket: tickets}
}

type Candidate struct {
	Protocol string `json:"protocol"`
	IP       string `json:"ip"`
	Port     int    `json:"port"`
	Type     string `json:"type"`
}

type HeartbeatRequest struct {
	DeviceID    string      `json:"device_id"`
	Hostname    string      `json:"hostname"`
	OSVersion   string      `json:"os_version"`
	Arch        string      `json:"arch"`
	Candidates  []Candidate `json:"candidates"`
	TimestampMs int64       `json:"timestamp_ms"`
	ClientType  string      `json:"client_type"`
}

type DeviceSummary struct {
	DeviceID   string `json:"device_id"`
	Hostname   string `json:"hostname"`
	ClientType string `json:"client_type"`
	Status     string `json:"status"`
	LastSeenAt string `json:"last_seen_at"`
	Role       string `json:"role"`
}

type PresenceResponse struct {
	DeviceID      string `json:"device_id"`
	Status        string `json:"status"`
	LastSeenAt    string `json:"last_seen_at"`
	SessionTicket string `json:"session_ticket,omitempty"`
	SessionID     string `json:"session_id,omitempty"`
	TicketTTLSec  int64  `json:"ticket_ttl_sec,omitempty"`
	Hostname      string `json:"hostname,omitempty"`
	ClientType    string `json:"client_type,omitempty"`
	Role          string `json:"role,omitempty"`
}

func (s *Service) Heartbeat(userID string, req HeartbeatRequest) error {
	if req.DeviceID == "" {
		return apierr.InvalidRequest("device_id required")
	}
	clientType := req.ClientType
	if clientType == "" {
		clientType = "windows"
	}
	if clientType != "macos" && clientType != "windows" {
		return apierr.InvalidRequest("invalid client_type")
	}
	raw, _ := json.Marshal(req.Candidates)
	now := time.Now().UTC()
	return s.store.UpsertDevice(store.Device{
		DeviceID:       req.DeviceID,
		UserID:         userID,
		ClientType:     clientType,
		Hostname:       req.Hostname,
		OSVersion:      req.OSVersion,
		Arch:           req.Arch,
		CandidatesJSON: string(raw),
		LastSeenAt:     now,
		CreatedAt:      now,
		UpdatedAt:      now,
	})
}

func (s *Service) List(userID string) ([]DeviceSummary, error) {
	devices, err := s.store.ListDevicesByUser(userID)
	if err != nil {
		return nil, apierr.Internal("list devices failed")
	}
	out := make([]DeviceSummary, 0, len(devices))
	now := time.Now().UTC()
	for _, d := range devices {
		out = append(out, DeviceSummary{
			DeviceID:   d.DeviceID,
			Hostname:   d.Hostname,
			ClientType: d.ClientType,
			Status:     statusOf(d.LastSeenAt, now, s.cfg.HeartbeatTimeout),
			LastSeenAt: d.LastSeenAt.UTC().Format(time.RFC3339Nano),
			Role:       roleOf(d.ClientType),
		})
	}
	return out, nil
}

func (s *Service) Presence(userID, fromDeviceID, targetDeviceID string) (*PresenceResponse, error) {
	d, err := s.store.GetDevice(targetDeviceID)
	if err != nil {
		if errors.Is(err, store.ErrNotFound) {
			return nil, apierr.NotFound("device not found")
		}
		return nil, apierr.Internal("get device failed")
	}
	if d.UserID != userID {
		return nil, apierr.Forbidden("无权控制该设备")
	}
	now := time.Now().UTC()
	st := statusOf(d.LastSeenAt, now, s.cfg.HeartbeatTimeout)
	resp := &PresenceResponse{
		DeviceID:   d.DeviceID,
		Status:     st,
		LastSeenAt: d.LastSeenAt.UTC().Format(time.RFC3339Nano),
		Hostname:   d.Hostname,
		ClientType: d.ClientType,
		Role:       roleOf(d.ClientType),
	}
	if st != "online" {
		return nil, apierr.DeviceOffline("目标设备离线")
	}
	if d.ClientType != "windows" {
		return nil, apierr.InvalidRequest("仅可远控 Windows 被控端")
	}
	issued, err := s.ticket.Issue(userID, fromDeviceID, targetDeviceID)
	if err != nil {
		return nil, err
	}
	resp.SessionTicket = issued.Ticket
	resp.SessionID = issued.SessionID
	resp.TicketTTLSec = issued.TTLSec
	return resp, nil
}

func statusOf(lastSeen, now time.Time, timeout time.Duration) string {
	if now.Sub(lastSeen) <= timeout {
		return "online"
	}
	return "offline"
}

func roleOf(clientType string) string {
	if clientType == "windows" {
		return "agent"
	}
	return "controller"
}
