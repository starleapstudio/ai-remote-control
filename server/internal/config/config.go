package config

import (
	"fmt"
	"os"
	"strconv"
	"strings"
	"time"
)

type Config struct {
	HTTPAddr         string
	SQLitePath       string
	JWTSecret        []byte
	TicketSecret     []byte
	AccessTTL        time.Duration
	RefreshTTL       time.Duration
	HeartbeatTimeout time.Duration
	TicketTTL        time.Duration
}

func Load() (Config, error) {
	cfg := Config{
		HTTPAddr:         envOr("IREMOTE_HTTP_ADDR", ":8080"),
		SQLitePath:       envOr("IREMOTE_SQLITE_PATH", "data/iremote.db"),
		AccessTTL:        durationSec("IREMOTE_ACCESS_TTL_SEC", 900),
		RefreshTTL:       durationSec("IREMOTE_REFRESH_TTL_SEC", 2592000),
		HeartbeatTimeout: durationSec("IREMOTE_HEARTBEAT_TIMEOUT_SEC", 45),
		TicketTTL:        durationSec("IREMOTE_TICKET_TTL_SEC", 60),
	}

	jwtSecret := os.Getenv("IREMOTE_JWT_SECRET")
	if jwtSecret == "" {
		jwtSecret = "dev-only-change-me-jwt-secret"
	}
	ticketSecret := os.Getenv("IREMOTE_TICKET_SECRET")
	if ticketSecret == "" {
		ticketSecret = jwtSecret
	}
	cfg.JWTSecret = []byte(jwtSecret)
	cfg.TicketSecret = []byte(ticketSecret)

	if len(cfg.JWTSecret) < 16 {
		return Config{}, fmt.Errorf("IREMOTE_JWT_SECRET must be at least 16 bytes")
	}
	return cfg, nil
}

func envOr(key, fallback string) string {
	if v := strings.TrimSpace(os.Getenv(key)); v != "" {
		return v
	}
	return fallback
}

func durationSec(key string, fallback int) time.Duration {
	raw := os.Getenv(key)
	if raw == "" {
		return time.Duration(fallback) * time.Second
	}
	n, err := strconv.Atoi(raw)
	if err != nil || n <= 0 {
		return time.Duration(fallback) * time.Second
	}
	return time.Duration(n) * time.Second
}
