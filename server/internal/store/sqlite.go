package store

import (
	"database/sql"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"time"

	_ "modernc.org/sqlite"
)

type SQLite struct {
	db *sql.DB
}

func OpenSQLite(path string) (*SQLite, error) {
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return nil, fmt.Errorf("mkdir db dir: %w", err)
	}
	db, err := sql.Open("sqlite", path)
	if err != nil {
		return nil, err
	}
	db.SetMaxOpenConns(1)
	s := &SQLite{db: db}
	if err := s.migrate(); err != nil {
		_ = db.Close()
		return nil, err
	}
	return s, nil
}

func (s *SQLite) Close() error {
	return s.db.Close()
}

func (s *SQLite) migrate() error {
	_, err := s.db.Exec(`
CREATE TABLE IF NOT EXISTS users (
  id TEXT PRIMARY KEY,
  username TEXT NOT NULL UNIQUE,
  password_hash TEXT NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS refresh_tokens (
  id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL,
  token_hash TEXT NOT NULL UNIQUE,
  expires_at TEXT NOT NULL,
  revoked_at TEXT,
  created_at TEXT NOT NULL,
  FOREIGN KEY(user_id) REFERENCES users(id)
);
CREATE TABLE IF NOT EXISTS devices (
  device_id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL,
  client_type TEXT NOT NULL,
  hostname TEXT NOT NULL DEFAULT '',
  os_version TEXT NOT NULL DEFAULT '',
  arch TEXT NOT NULL DEFAULT '',
  candidates_json TEXT NOT NULL DEFAULT '[]',
  last_seen_at TEXT NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  FOREIGN KEY(user_id) REFERENCES users(id)
);
CREATE TABLE IF NOT EXISTS ticket_consumptions (
  nonce TEXT PRIMARY KEY,
  session_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  consumed_at TEXT NOT NULL
);
`)
	return err
}

func (s *SQLite) CreateUser(u User) error {
	_, err := s.db.Exec(
		`INSERT INTO users(id, username, password_hash, created_at, updated_at) VALUES(?,?,?,?,?)`,
		u.ID, u.Username, u.PasswordHash, fmtTime(u.CreatedAt), fmtTime(u.UpdatedAt),
	)
	if err != nil && strings.Contains(strings.ToLower(err.Error()), "unique") {
		return ErrConflict
	}
	return err
}

func (s *SQLite) GetUserByUsername(username string) (*User, error) {
	row := s.db.QueryRow(
		`SELECT id, username, password_hash, created_at, updated_at FROM users WHERE username = ?`,
		username,
	)
	var u User
	var created, updated string
	if err := row.Scan(&u.ID, &u.Username, &u.PasswordHash, &created, &updated); err != nil {
		if err == sql.ErrNoRows {
			return nil, ErrNotFound
		}
		return nil, err
	}
	u.CreatedAt = parseTime(created)
	u.UpdatedAt = parseTime(updated)
	return &u, nil
}

func (s *SQLite) GetUserByID(id string) (*User, error) {
	row := s.db.QueryRow(
		`SELECT id, username, password_hash, created_at, updated_at FROM users WHERE id = ?`,
		id,
	)
	var u User
	var created, updated string
	if err := row.Scan(&u.ID, &u.Username, &u.PasswordHash, &created, &updated); err != nil {
		if err == sql.ErrNoRows {
			return nil, ErrNotFound
		}
		return nil, err
	}
	u.CreatedAt = parseTime(created)
	u.UpdatedAt = parseTime(updated)
	return &u, nil
}

func (s *SQLite) UpdatePassword(userID, passwordHash string, at time.Time) error {
	res, err := s.db.Exec(
		`UPDATE users SET password_hash = ?, updated_at = ? WHERE id = ?`,
		passwordHash, fmtTime(at), userID,
	)
	if err != nil {
		return err
	}
	n, _ := res.RowsAffected()
	if n == 0 {
		return ErrNotFound
	}
	return nil
}

func (s *SQLite) InsertRefreshToken(t RefreshToken) error {
	var revoked any
	if t.RevokedAt != nil {
		revoked = fmtTime(*t.RevokedAt)
	}
	_, err := s.db.Exec(
		`INSERT INTO refresh_tokens(id, user_id, token_hash, expires_at, revoked_at, created_at) VALUES(?,?,?,?,?,?)`,
		t.ID, t.UserID, t.TokenHash, fmtTime(t.ExpiresAt), revoked, fmtTime(t.CreatedAt),
	)
	return err
}

func (s *SQLite) GetRefreshByHash(tokenHash string) (*RefreshToken, error) {
	row := s.db.QueryRow(
		`SELECT id, user_id, token_hash, expires_at, revoked_at, created_at FROM refresh_tokens WHERE token_hash = ?`,
		tokenHash,
	)
	var t RefreshToken
	var exp, created string
	var revoked sql.NullString
	if err := row.Scan(&t.ID, &t.UserID, &t.TokenHash, &exp, &revoked, &created); err != nil {
		if err == sql.ErrNoRows {
			return nil, ErrNotFound
		}
		return nil, err
	}
	t.ExpiresAt = parseTime(exp)
	t.CreatedAt = parseTime(created)
	if revoked.Valid {
		tm := parseTime(revoked.String)
		t.RevokedAt = &tm
	}
	return &t, nil
}

func (s *SQLite) RevokeRefresh(id string, at time.Time) error {
	_, err := s.db.Exec(`UPDATE refresh_tokens SET revoked_at = ? WHERE id = ?`, fmtTime(at), id)
	return err
}

func (s *SQLite) RevokeAllRefreshForUser(userID string, at time.Time) error {
	_, err := s.db.Exec(
		`UPDATE refresh_tokens SET revoked_at = ? WHERE user_id = ? AND revoked_at IS NULL`,
		fmtTime(at), userID,
	)
	return err
}

func (s *SQLite) UpsertDevice(d Device) error {
	_, err := s.db.Exec(`
INSERT INTO devices(device_id, user_id, client_type, hostname, os_version, arch, candidates_json, last_seen_at, created_at, updated_at)
VALUES(?,?,?,?,?,?,?,?,?,?)
ON CONFLICT(device_id) DO UPDATE SET
  user_id=excluded.user_id,
  client_type=excluded.client_type,
  hostname=excluded.hostname,
  os_version=excluded.os_version,
  arch=excluded.arch,
  candidates_json=excluded.candidates_json,
  last_seen_at=excluded.last_seen_at,
  updated_at=excluded.updated_at
`, d.DeviceID, d.UserID, d.ClientType, d.Hostname, d.OSVersion, d.Arch, d.CandidatesJSON,
		fmtTime(d.LastSeenAt), fmtTime(d.CreatedAt), fmtTime(d.UpdatedAt))
	return err
}

func (s *SQLite) ListDevicesByUser(userID string) ([]Device, error) {
	rows, err := s.db.Query(`
SELECT device_id, user_id, client_type, hostname, os_version, arch, candidates_json, last_seen_at, created_at, updated_at
FROM devices WHERE user_id = ? ORDER BY hostname ASC, device_id ASC`, userID)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []Device
	for rows.Next() {
		var d Device
		var last, created, updated string
		if err := rows.Scan(&d.DeviceID, &d.UserID, &d.ClientType, &d.Hostname, &d.OSVersion, &d.Arch,
			&d.CandidatesJSON, &last, &created, &updated); err != nil {
			return nil, err
		}
		d.LastSeenAt = parseTime(last)
		d.CreatedAt = parseTime(created)
		d.UpdatedAt = parseTime(updated)
		out = append(out, d)
	}
	return out, rows.Err()
}

func (s *SQLite) GetDevice(deviceID string) (*Device, error) {
	row := s.db.QueryRow(`
SELECT device_id, user_id, client_type, hostname, os_version, arch, candidates_json, last_seen_at, created_at, updated_at
FROM devices WHERE device_id = ?`, deviceID)
	var d Device
	var last, created, updated string
	if err := row.Scan(&d.DeviceID, &d.UserID, &d.ClientType, &d.Hostname, &d.OSVersion, &d.Arch,
		&d.CandidatesJSON, &last, &created, &updated); err != nil {
		if err == sql.ErrNoRows {
			return nil, ErrNotFound
		}
		return nil, err
	}
	d.LastSeenAt = parseTime(last)
	d.CreatedAt = parseTime(created)
	d.UpdatedAt = parseTime(updated)
	return &d, nil
}

func (s *SQLite) ConsumeTicketNonce(nonce, sessionID, userID string, at time.Time) error {
	_, err := s.db.Exec(
		`INSERT INTO ticket_consumptions(nonce, session_id, user_id, consumed_at) VALUES(?,?,?,?)`,
		nonce, sessionID, userID, fmtTime(at),
	)
	if err != nil && strings.Contains(strings.ToLower(err.Error()), "unique") {
		return ErrConflict
	}
	return err
}

func fmtTime(t time.Time) string {
	return t.UTC().Format(time.RFC3339Nano)
}

func parseTime(s string) time.Time {
	t, err := time.Parse(time.RFC3339Nano, s)
	if err != nil {
		t, _ = time.Parse(time.RFC3339, s)
	}
	return t
}
