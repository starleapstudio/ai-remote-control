package health

import (
	"encoding/json"
	"net/http"
)

// Status is the /healthz payload.
type Status struct {
	Status string `json:"status"`
}

// HandleHealthz returns a simple liveness JSON body.
func HandleHealthz(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodGet {
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(Status{Status: "ok"})
}
