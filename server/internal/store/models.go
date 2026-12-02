package store

import "time"

type User struct {
	ID           string
	Username     string
	PasswordHash string
	CreatedAt    time.Time
	UpdatedAt    time.Time
}

type RefreshToken struct {
	ID        string
	UserID    string
	TokenHash string
	ExpiresAt time.Time
	RevokedAt *time.Time
	CreatedAt time.Time
}

type Device struct {
	DeviceID       string
	UserID         string
	ClientType     string
	Hostname       string
	OSVersion      string
	Arch           string
	CandidatesJSON string
	LastSeenAt     time.Time
	CreatedAt      time.Time
	UpdatedAt      time.Time
}

type TicketConsume struct {
	Nonce      string
	SessionID  string
	UserID     string
	ConsumedAt time.Time
}
