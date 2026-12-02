package ticket

import (
	"fmt"
	"time"

	"github.com/golang-jwt/jwt/v5"
	"github.com/google/uuid"
	"github.com/starleapstudio/ai-remote-control/server/internal/apierr"
	"github.com/starleapstudio/ai-remote-control/server/internal/store"
)

type Claims struct {
	SessionID    string `json:"session_id"`
	UserID       string `json:"user_id"`
	FromDeviceID string `json:"from_device_id"`
	ToDeviceID   string `json:"to_device_id"`
	Nonce        string `json:"nonce"`
	jwt.RegisteredClaims
}

type Service struct {
	secret []byte
	ttl    time.Duration
	store  *store.SQLite
}

func NewService(secret []byte, ttl time.Duration, st *store.SQLite) *Service {
	return &Service{secret: secret, ttl: ttl, store: st}
}

type Issued struct {
	Ticket    string
	SessionID string
	TTLSec    int64
}

func (s *Service) Issue(userID, fromDeviceID, toDeviceID string) (*Issued, error) {
	sessionID := "sess_" + uuid.NewString()
	nonce := uuid.NewString()
	exp := time.Now().UTC().Add(s.ttl)
	claims := Claims{
		SessionID:    sessionID,
		UserID:       userID,
		FromDeviceID: fromDeviceID,
		ToDeviceID:   toDeviceID,
		Nonce:        nonce,
		RegisteredClaims: jwt.RegisteredClaims{
			ExpiresAt: jwt.NewNumericDate(exp),
			IssuedAt:  jwt.NewNumericDate(time.Now().UTC()),
			ID:        nonce,
		},
	}
	tok := jwt.NewWithClaims(jwt.SigningMethodHS256, claims)
	signed, err := tok.SignedString(s.secret)
	if err != nil {
		return nil, apierr.Internal("issue ticket failed")
	}
	return &Issued{Ticket: signed, SessionID: sessionID, TTLSec: int64(s.ttl.Seconds())}, nil
}

func (s *Service) Validate(raw string) (*Claims, error) {
	parsed, err := jwt.ParseWithClaims(raw, &Claims{}, func(t *jwt.Token) (any, error) {
		if t.Method != jwt.SigningMethodHS256 {
			return nil, fmt.Errorf("unexpected method")
		}
		return s.secret, nil
	})
	if err != nil {
		return nil, apierr.TicketInvalid("session_ticket invalid")
	}
	claims, ok := parsed.Claims.(*Claims)
	if !ok || !parsed.Valid {
		return nil, apierr.TicketInvalid("session_ticket invalid")
	}
	return claims, nil
}

// TryConsume validates then marks nonce used once (for Issue #2 signaling).
func (s *Service) TryConsume(raw string) (*Claims, error) {
	claims, err := s.Validate(raw)
	if err != nil {
		return nil, err
	}
	if err := s.store.ConsumeTicketNonce(claims.Nonce, claims.SessionID, claims.UserID, time.Now().UTC()); err != nil {
		if err == store.ErrConflict {
			return nil, apierr.TicketInvalid("session_ticket already consumed")
		}
		return nil, apierr.Internal("consume ticket failed")
	}
	return claims, nil
}
