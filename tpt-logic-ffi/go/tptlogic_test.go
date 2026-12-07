package tptlogic

import (
	"errors"
	"testing"
)

const violated = `{"requires":[{"terms":[{"coeff":"1","var":"c"}],"constant":"-0.94","op":"=="}],` +
	`"ensures":[{"label":"C1","terms":[{"coeff":"1","var":"c"}],"constant":"-0.95","op":">="}]}`

const proven = `{"requires":[{"terms":[{"coeff":"1","var":"c"}],"constant":"-0.96","op":"=="}],` +
	`"ensures":[{"terms":[{"coeff":"1","var":"c"}],"constant":"-0.95","op":">="}]}`

func TestAbiVersion(t *testing.T) {
	if v := ABIVersion(); v != 1 {
		t.Fatalf("ABI version %d, want 1", v)
	}
}

func TestViolationReportsConstraintIndex(t *testing.T) {
	c, err := ParseJSON([]byte(violated))
	if err != nil {
		t.Fatal(err)
	}
	defer c.Free()
	_, err = Verify(c)
	var v *Violation
	if !errors.As(err, &v) || v.Index != 0 {
		t.Fatalf("expected violation at index 0, got %v", err)
	}
}

func TestProofRoundTrip(t *testing.T) {
	c, err := ParseJSON([]byte(proven))
	if err != nil {
		t.Fatal(err)
	}
	defer c.Free()
	p, err := Verify(c)
	if err != nil {
		t.Fatalf("expected proof, got %v", err)
	}
	if p.ProvenCount() != 1 {
		t.Fatalf("proven count %d, want 1", p.ProvenCount())
	}
	if err := p.Free(); err != nil {
		t.Fatal(err)
	}
	if err := p.Free(); err == nil {
		t.Fatal("double free of proof was not refused")
	}
}

func TestDoubleFreeIsRefused(t *testing.T) {
	c, err := ParseJSON([]byte("{}"))
	if err != nil {
		t.Fatal(err)
	}
	if err := c.Free(); err != nil {
		t.Fatal(err)
	}
	if err := c.Free(); err == nil {
		t.Fatal("double free of contract was not refused")
	}
}

func TestMaliciousAndMalformedInput(t *testing.T) {
	_, err := ParseJSON([]byte(`{"a":1,"a":2}`))
	var e *Error
	if !errors.As(err, &e) || e.Code != ErrMalicious {
		t.Fatalf("duplicate keys: want ErrMalicious, got %v", err)
	}
	_, err = ParseJSON([]byte(`{"ensures": [`))
	if !errors.As(err, &e) || e.Code != ErrSyntax {
		t.Fatalf("truncated JSON: want ErrSyntax, got %v", err)
	}
	_, err = ParseJSON(nil)
	if !errors.As(err, &e) || e.Code != ErrSyntax {
		t.Fatalf("empty input: want ErrSyntax, got %v", err)
	}
}
