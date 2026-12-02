package apierr

import "net/http"

type Error struct {
	Code       string `json:"code"`
	Message    string `json:"message"`
	TraceID    string `json:"trace_id,omitempty"`
	HTTPStatus int    `json:"-"`
}

func (e *Error) Error() string {
	return e.Code + ": " + e.Message
}

func New(code, message string, status int) *Error {
	return &Error{Code: code, Message: message, HTTPStatus: status}
}

func InvalidRequest(msg string) *Error {
	return New("invalid_request", msg, http.StatusBadRequest)
}

func Unauthorized(msg string) *Error {
	return New("unauthorized", msg, http.StatusUnauthorized)
}

func Forbidden(msg string) *Error {
	return New("forbidden", msg, http.StatusForbidden)
}

func Conflict(msg string) *Error {
	return New("conflict", msg, http.StatusConflict)
}

func DeviceOffline(msg string) *Error {
	return New("device_offline", msg, http.StatusConflict)
}

func NotFound(msg string) *Error {
	return New("not_found", msg, http.StatusNotFound)
}

func Internal(msg string) *Error {
	return New("internal_error", msg, http.StatusInternalServerError)
}

func TicketInvalid(msg string) *Error {
	return New("ticket_invalid", msg, http.StatusUnauthorized)
}
