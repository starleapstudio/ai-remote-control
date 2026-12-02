package contracts_test

import (
	"encoding/json"
	"os"
	"path/filepath"
	"runtime"
	"testing"
)

func vectorsDir(t *testing.T) string {
	t.Helper()
	_, file, _, ok := runtime.Caller(0)
	if !ok {
		t.Fatal("runtime.Caller failed")
	}
	// server/internal/contracts -> repo root
	root := filepath.Clean(filepath.Join(filepath.Dir(file), "..", "..", ".."))
	return filepath.Join(root, "contracts", "test-vectors")
}

func TestErrorCodesVector(t *testing.T) {
	data, err := os.ReadFile(filepath.Join(vectorsDir(t), "error-codes.json"))
	if err != nil {
		t.Fatal(err)
	}
	var payload struct {
		Version int      `json:"version"`
		Codes   []string `json:"codes"`
	}
	if err := json.Unmarshal(data, &payload); err != nil {
		t.Fatal(err)
	}
	if payload.Version != 1 {
		t.Fatalf("version = %d", payload.Version)
	}
	if len(payload.Codes) < 5 {
		t.Fatalf("expected error codes, got %d", len(payload.Codes))
	}
}

func TestJSONVectorsParse(t *testing.T) {
	dir := vectorsDir(t)
	files := []string{
		"signaling-conn-offer.json",
		"video-fragment-logical.json",
		"input-mouse-move.json",
	}
	for _, name := range files {
		raw, err := os.ReadFile(filepath.Join(dir, name))
		if err != nil {
			t.Fatalf("%s: %v", name, err)
		}
		var v any
		if err := json.Unmarshal(raw, &v); err != nil {
			t.Fatalf("%s json: %v", name, err)
		}
	}
}
