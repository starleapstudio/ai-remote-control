package main

import (
	"log"
	"net/http"
	"os"

	"github.com/starleapstudio/ai-remote-control/server/internal/health"
)

func main() {
	addr := envOr("IREMOTE_HTTP_ADDR", ":8080")
	mux := http.NewServeMux()
	mux.HandleFunc("/healthz", health.HandleHealthz)

	log.Printf("iremote-server listening on %s (phase0 stub)", addr)
	if err := http.ListenAndServe(addr, mux); err != nil {
		log.Fatal(err)
	}
}

func envOr(key, fallback string) string {
	if v := os.Getenv(key); v != "" {
		return v
	}
	return fallback
}
