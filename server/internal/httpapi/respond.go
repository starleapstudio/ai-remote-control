package httpapi

import (
	"encoding/json"
	"net/http"

	"github.com/starleapstudio/ai-remote-control/server/internal/apierr"
)

func writeJSON(w http.ResponseWriter, status int, v any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(v)
}

func writeErr(w http.ResponseWriter, r *http.Request, err error) {
	traceID := traceIDFrom(r.Context())
	if ae, ok := err.(*apierr.Error); ok {
		ae.TraceID = traceID
		writeJSON(w, ae.HTTPStatus, ae)
		return
	}
	writeJSON(w, http.StatusInternalServerError, &apierr.Error{
		Code:    "internal_error",
		Message: "internal error",
		TraceID: traceID,
	})
}
