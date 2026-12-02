package auth

import (
	"errors"
	"strings"
	"time"
	"unicode/utf8"

	"github.com/google/uuid"
	"github.com/starleapstudio/ai-remote-control/server/internal/apierr"
	"github.com/starleapstudio/ai-remote-control/server/internal/config"
	"github.com/starleapstudio/ai-remote-control/server/internal/store"
)

type Service struct {
	store *store.SQLite
	cfg   config.Config
}

func NewService(st *store.SQLite, cfg config.Config) *Service {
	return &Service{store: st, cfg: cfg}
}

type TokenPair struct {
	AccessToken  string `json:"access_token"`
	RefreshToken string `json:"refresh_token"`
	ExpiresIn    int64  `json:"expires_in"`
}

func (s *Service) Register(username, password string) (*TokenPair, error) {
	username, err := normalizeUsername(username)
	if err != nil {
		return nil, err
	}
	if err := validatePassword(password); err != nil {
		return nil, err
	}
	hash, err := HashPassword(password)
	if err != nil {
		return nil, apierr.Internal("hash password failed")
	}
	now := time.Now().UTC()
	u := store.User{
		ID:           uuid.NewString(),
		Username:     username,
		PasswordHash: hash,
		CreatedAt:    now,
		UpdatedAt:    now,
	}
	if err := s.store.CreateUser(u); err != nil {
		if errors.Is(err, store.ErrConflict) {
			return nil, apierr.Conflict("用户名已被注册")
		}
		return nil, apierr.Internal("create user failed")
	}
	return s.issuePair(u, "", "")
}

func (s *Service) Login(username, password, deviceID, clientType string) (*TokenPair, error) {
	username, err := normalizeUsername(username)
	if err != nil {
		return nil, err
	}
	if clientType != "macos" && clientType != "windows" {
		return nil, apierr.InvalidRequest("client_type must be macos or windows")
	}
	if clientType == "windows" && strings.TrimSpace(deviceID) == "" {
		return nil, apierr.InvalidRequest("device_id required for windows")
	}
	u, err := s.store.GetUserByUsername(username)
	if err != nil {
		if errors.Is(err, store.ErrNotFound) {
			return nil, apierr.Unauthorized("用户名或密码错误")
		}
		return nil, apierr.Internal("lookup user failed")
	}
	if !VerifyPassword(password, u.PasswordHash) {
		return nil, apierr.Unauthorized("用户名或密码错误")
	}
	if deviceID != "" {
		now := time.Now().UTC()
		_ = s.store.UpsertDevice(store.Device{
			DeviceID:       deviceID,
			UserID:         u.ID,
			ClientType:     clientType,
			CandidatesJSON: "[]",
			LastSeenAt:     now,
			CreatedAt:      now,
			UpdatedAt:      now,
		})
	}
	return s.issuePair(*u, deviceID, clientType)
}

func (s *Service) Refresh(rawRefresh string) (*TokenPair, error) {
	if strings.TrimSpace(rawRefresh) == "" {
		return nil, apierr.Unauthorized("missing refresh_token")
	}
	rec, err := s.store.GetRefreshByHash(HashToken(rawRefresh))
	if err != nil {
		return nil, apierr.Unauthorized("refresh_token invalid")
	}
	now := time.Now().UTC()
	if rec.RevokedAt != nil || now.After(rec.ExpiresAt) {
		return nil, apierr.Unauthorized("refresh_token invalid")
	}
	if err := s.store.RevokeRefresh(rec.ID, now); err != nil {
		return nil, apierr.Internal("revoke refresh failed")
	}
	u, err := s.store.GetUserByID(rec.UserID)
	if err != nil {
		return nil, apierr.Unauthorized("refresh_token invalid")
	}
	return s.issuePair(*u, "", "")
}

func (s *Service) ChangePassword(userID, oldPassword, newPassword string) error {
	if err := validatePassword(newPassword); err != nil {
		return err
	}
	u, err := s.store.GetUserByID(userID)
	if err != nil {
		return apierr.Unauthorized("unauthorized")
	}
	if !VerifyPassword(oldPassword, u.PasswordHash) {
		return apierr.Unauthorized("用户名或密码错误")
	}
	hash, err := HashPassword(newPassword)
	if err != nil {
		return apierr.Internal("hash password failed")
	}
	now := time.Now().UTC()
	if err := s.store.UpdatePassword(userID, hash, now); err != nil {
		return apierr.Internal("update password failed")
	}
	_ = s.store.RevokeAllRefreshForUser(userID, now)
	return nil
}

func (s *Service) issuePair(u store.User, deviceID, clientType string) (*TokenPair, error) {
	access, _, err := IssueAccessToken(s.cfg.JWTSecret, s.cfg.AccessTTL, u.ID, u.Username, deviceID, clientType)
	if err != nil {
		return nil, apierr.Internal("issue access token failed")
	}
	refresh, err := RandomToken()
	if err != nil {
		return nil, apierr.Internal("issue refresh token failed")
	}
	now := time.Now().UTC()
	if err := s.store.InsertRefreshToken(store.RefreshToken{
		ID:        uuid.NewString(),
		UserID:    u.ID,
		TokenHash: HashToken(refresh),
		ExpiresAt: now.Add(s.cfg.RefreshTTL),
		CreatedAt: now,
	}); err != nil {
		return nil, apierr.Internal("store refresh token failed")
	}
	return &TokenPair{
		AccessToken:  access,
		RefreshToken: refresh,
		ExpiresIn:    int64(s.cfg.AccessTTL.Seconds()),
	}, nil
}

func normalizeUsername(username string) (string, error) {
	u := strings.ToLower(strings.TrimSpace(username))
	n := utf8.RuneCountInString(u)
	if n < 3 || n > 64 {
		return "", apierr.InvalidRequest("username length must be 3-64")
	}
	for _, r := range u {
		ok := (r >= 'a' && r <= 'z') || (r >= '0' && r <= '9') || r == '_' || r == '-' || r == '.'
		if !ok {
			return "", apierr.InvalidRequest("username has invalid characters")
		}
	}
	return u, nil
}

func validatePassword(password string) error {
	n := utf8.RuneCountInString(password)
	if n < 8 || n > 128 {
		return apierr.InvalidRequest("password length must be 8-128")
	}
	return nil
}
