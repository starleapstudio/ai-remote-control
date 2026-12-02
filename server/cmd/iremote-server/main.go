package main

import (
	"log"
	"net/http"

	"github.com/starleapstudio/ai-remote-control/server/internal/auth"
	"github.com/starleapstudio/ai-remote-control/server/internal/config"
	"github.com/starleapstudio/ai-remote-control/server/internal/device"
	"github.com/starleapstudio/ai-remote-control/server/internal/httpapi"
	"github.com/starleapstudio/ai-remote-control/server/internal/store"
	"github.com/starleapstudio/ai-remote-control/server/internal/ticket"
)

func main() {
	cfg, err := config.Load()
	if err != nil {
		log.Fatal(err)
	}
	st, err := store.OpenSQLite(cfg.SQLitePath)
	if err != nil {
		log.Fatal(err)
	}
	defer st.Close()

	authSvc := auth.NewService(st, cfg)
	ticketSvc := ticket.NewService(cfg.TicketSecret, cfg.TicketTTL, st)
	deviceSvc := device.NewService(st, cfg, ticketSvc)
	srv := httpapi.New(cfg, authSvc, deviceSvc, ticketSvc)

	log.Printf("iremote-server listening on %s sqlite=%s", cfg.HTTPAddr, cfg.SQLitePath)
	if err := http.ListenAndServe(cfg.HTTPAddr, srv.Handler()); err != nil {
		log.Fatal(err)
	}
}
