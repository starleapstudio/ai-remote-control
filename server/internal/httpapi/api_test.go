package httpapi_test

import (
	"bytes"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"testing"
	"time"

	"github.com/starleapstudio/ai-remote-control/server/internal/auth"
	"github.com/starleapstudio/ai-remote-control/server/internal/config"
	"github.com/starleapstudio/ai-remote-control/server/internal/device"
	"github.com/starleapstudio/ai-remote-control/server/internal/httpapi"
	"github.com/starleapstudio/ai-remote-control/server/internal/store"
	"github.com/starleapstudio/ai-remote-control/server/internal/ticket"
)

func setupServer(t *testing.T) http.Handler {
	t.Helper()
	dir := t.TempDir()
	cfg := config.Config{
		HTTPAddr:         ":0",
		SQLitePath:       filepath.Join(dir, "test.db"),
		JWTSecret:        []byte("0123456789abcdef"),
		TicketSecret:     []byte("0123456789abcdef"),
		AccessTTL:        time.Minute,
		RefreshTTL:       time.Hour,
		HeartbeatTimeout: 2 * time.Second,
		TicketTTL:        time.Minute,
	}
	st, err := store.OpenSQLite(cfg.SQLitePath)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = st.Close() })
	authSvc := auth.NewService(st, cfg)
	ticketSvc := ticket.NewService(cfg.TicketSecret, cfg.TicketTTL, st)
	deviceSvc := device.NewService(st, cfg, ticketSvc)
	return httpapi.New(cfg, authSvc, deviceSvc, ticketSvc).Handler()
}

func doJSON(t *testing.T, h http.Handler, method, path string, body any, token string) (int, map[string]any) {
	t.Helper()
	var rdr io.Reader
	if body != nil {
		b, _ := json.Marshal(body)
		rdr = bytes.NewReader(b)
	}
	req := httptest.NewRequest(method, path, rdr)
	if body != nil {
		req.Header.Set("Content-Type", "application/json")
	}
	if token != "" {
		req.Header.Set("Authorization", "Bearer "+token)
	}
	rr := httptest.NewRecorder()
	h.ServeHTTP(rr, req)
	var out map[string]any
	if rr.Body.Len() > 0 && rr.Header().Get("Content-Type") != "" {
		_ = json.Unmarshal(rr.Body.Bytes(), &out)
	}
	return rr.Code, out
}

func TestAuthHeartbeatPresenceFlow(t *testing.T) {
	h := setupServer(t)

	code, body := doJSON(t, h, http.MethodPost, "/api/v1/auth/register", map[string]string{
		"username": "alice",
		"password": "password1",
	}, "")
	if code != http.StatusCreated {
		t.Fatalf("register status=%d body=%v", code, body)
	}

	code, body = doJSON(t, h, http.MethodPost, "/api/v1/auth/login", map[string]string{
		"username":    "alice",
		"password":    "password1",
		"client_type": "windows",
		"device_id":   "win-1",
	}, "")
	if code != 200 {
		t.Fatalf("login win status=%d body=%v", code, body)
	}
	winAccess := body["access_token"].(string)

	code, body = doJSON(t, h, http.MethodPost, "/api/v1/devices/heartbeat", map[string]any{
		"device_id":    "win-1",
		"hostname":     "DESKTOP-HOME",
		"os_version":   "11",
		"arch":         "x86_64",
		"client_type":  "windows",
		"candidates":   []any{},
		"timestamp_ms": time.Now().UnixMilli(),
	}, winAccess)
	if code != 200 {
		t.Fatalf("heartbeat status=%d body=%v", code, body)
	}

	code, body = doJSON(t, h, http.MethodPost, "/api/v1/auth/login", map[string]string{
		"username":    "alice",
		"password":    "password1",
		"client_type": "macos",
		"device_id":   "mac-1",
	}, "")
	if code != 200 {
		t.Fatalf("login mac status=%d body=%v", code, body)
	}
	macAccess := body["access_token"].(string)

	code, body = doJSON(t, h, http.MethodGet, "/api/v1/devices", nil, macAccess)
	if code != 200 {
		t.Fatalf("list status=%d body=%v", code, body)
	}

	code, body = doJSON(t, h, http.MethodGet, "/api/v1/devices/win-1/presence", nil, macAccess)
	if code != 200 {
		t.Fatalf("presence status=%d body=%v", code, body)
	}
	if body["session_ticket"] == nil || body["session_ticket"] == "" {
		t.Fatalf("expected session_ticket, body=%v", body)
	}
	ticket := body["session_ticket"].(string)

	code, body = doJSON(t, h, http.MethodPost, "/api/v1/tickets/validate", map[string]string{
		"session_ticket": ticket,
	}, macAccess)
	if code != 200 {
		t.Fatalf("validate ticket status=%d body=%v", code, body)
	}

	code, body = doJSON(t, h, http.MethodPost, "/api/v1/auth/login", map[string]string{
		"username":    "alice",
		"password":    "badpass12",
		"client_type": "macos",
	}, "")
	if code != 401 || body["code"] != "unauthorized" {
		t.Fatalf("bad login got status=%d body=%v", code, body)
	}
}

func TestRefreshRotationAndOfflinePresence(t *testing.T) {
	h := setupServer(t)
	_, body := doJSON(t, h, http.MethodPost, "/api/v1/auth/register", map[string]string{
		"username": "bob",
		"password": "password1",
	}, "")
	refresh := body["refresh_token"].(string)

	code, body := doJSON(t, h, http.MethodPost, "/api/v1/auth/refresh", map[string]string{
		"refresh_token": refresh,
	}, "")
	if code != 200 {
		t.Fatalf("refresh status=%d body=%v", code, body)
	}
	code, body = doJSON(t, h, http.MethodPost, "/api/v1/auth/refresh", map[string]string{
		"refresh_token": refresh,
	}, "")
	if code != 401 {
		t.Fatalf("old refresh should fail, status=%d body=%v", code, body)
	}

	_, body = doJSON(t, h, http.MethodPost, "/api/v1/auth/login", map[string]string{
		"username":    "bob",
		"password":    "password1",
		"client_type": "macos",
		"device_id":   "mac-bob",
	}, "")
	macAccess := body["access_token"].(string)

	code, body = doJSON(t, h, http.MethodGet, "/api/v1/devices/missing/presence", nil, macAccess)
	if code != 404 {
		t.Fatalf("missing device status=%d body=%v", code, body)
	}
}

func TestChangePasswordAndOfflinePresence(t *testing.T) {
	h := setupServer(t)
	_, body := doJSON(t, h, http.MethodPost, "/api/v1/auth/register", map[string]string{
		"username": "carol",
		"password": "password1",
	}, "")
	access := body["access_token"].(string)
	refresh := body["refresh_token"].(string)

	code, body := doJSON(t, h, http.MethodPost, "/api/v1/auth/change-password", map[string]string{
		"old_password": "password1",
		"new_password": "password2",
	}, access)
	if code != http.StatusNoContent {
		t.Fatalf("change password status=%d body=%v", code, body)
	}

	code, _ = doJSON(t, h, http.MethodPost, "/api/v1/auth/refresh", map[string]string{
		"refresh_token": refresh,
	}, "")
	if code != 401 {
		t.Fatalf("refresh after password change should fail, status=%d", code)
	}

	code, body = doJSON(t, h, http.MethodPost, "/api/v1/auth/login", map[string]string{
		"username":    "carol",
		"password":    "password2",
		"client_type": "windows",
		"device_id":   "win-old",
	}, "")
	if code != 200 {
		t.Fatalf("login with new password status=%d body=%v", code, body)
	}
	winAccess := body["access_token"].(string)
	_, _ = doJSON(t, h, http.MethodPost, "/api/v1/devices/heartbeat", map[string]any{
		"device_id":    "win-old",
		"hostname":     "OLD",
		"client_type":  "windows",
		"candidates":   []any{},
		"timestamp_ms": time.Now().UnixMilli(),
	}, winAccess)

	code, body = doJSON(t, h, http.MethodPost, "/api/v1/auth/login", map[string]string{
		"username":    "carol",
		"password":    "password2",
		"client_type": "macos",
		"device_id":   "mac-carol",
	}, "")
	macAccess := body["access_token"].(string)

	time.Sleep(3 * time.Second) // heartbeat timeout in setupServer is 2s
	code, body = doJSON(t, h, http.MethodGet, "/api/v1/devices/win-old/presence", nil, macAccess)
	if code != 409 || body["code"] != "device_offline" {
		t.Fatalf("expected offline presence, status=%d body=%v", code, body)
	}
}
