package signaling

import (
	"testing"
)

func TestHubForwardPeerOffline(t *testing.T) {
	h := NewHub()
	c := &Client{
		DeviceID: "mac-1",
		UserID:   "u1",
		Send:     make(chan []byte, 4),
	}
	h.Register(c)
	h.Forward("mac-1", []byte(`{"type":"conn_offer","session_id":"s1","seq":1,"to_device_id":"win-missing","from_device_id":"mac-1"}`))
	select {
	case msg := <-c.Send:
		if len(msg) == 0 {
			t.Fatal("empty")
		}
	default:
		t.Fatal("expected peer_offline feedback")
	}
	h.Unregister("mac-1")
}
