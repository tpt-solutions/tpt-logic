// Package tptlogic is a thin cgo binding over the tpt-logic C ABI.
//
// Build the static library first, from the repository root:
//
//	cargo build -p tpt-logic-ffi --release
//
// Requires a C toolchain (cgo). Handles are opaque uint64 values; every
// handle must be freed exactly once.
package tptlogic

/*
#cgo CFLAGS: -I${SRCDIR}/../include
#cgo LDFLAGS: -L${SRCDIR}/../../target/release -ltpt_logic_ffi
#cgo linux LDFLAGS: -ldl -lpthread -lm
#include <stdlib.h>
#include <string.h>
#include "tpt_logic.h"
*/
import "C"

import (
	"fmt"
	"unsafe"
)

// Error codes mirrored from tpt_logic.h.
const (
	ErrOK              = C.TPT_ERR_OK
	ErrSyntax          = C.TPT_ERR_SYNTAX
	ErrSchema          = C.TPT_ERR_SCHEMA
	ErrMalicious       = C.TPT_ERR_MALICIOUS
	ErrViolated        = C.TPT_ERR_VIOLATED
	ErrSolverLimit     = C.TPT_ERR_SOLVER_LIMIT
	ErrInvalidContract = C.TPT_ERR_INVALID_CONTRACT
	ErrInvalidHandle   = C.TPT_ERR_INVALID_HANDLE
	ErrNullInput       = C.TPT_ERR_NULL_INPUT
)

// ABIVersion returns the version of the linked C ABI.
func ABIVersion() uint32 {
	return uint32(C.tpt_logic_abi_version())
}

// Error is returned when the library refuses a call. Code is one of the Err* constants.
type Error struct {
	Code int
}

func (e *Error) Error() string {
	return fmt.Sprintf("tpt-logic error code %d", e.Code)
}

// Violation is returned by Verify when a specific ensures constraint is not proven.
type Violation struct {
	// Index of the failing constraint in the contract's ensures list.
	Index int
}

func (v *Violation) Error() string {
	return fmt.Sprintf("ContractViolation(ensures[%d])", v.Index)
}

// Contract is an opaque handle to a parsed contract.
type Contract struct{ h C.uint64_t }

// Proof is an opaque handle to a successful verification.
type Proof struct{ h C.uint64_t }

func lastError() error {
	return &Error{Code: int(C.tpt_last_error())}
}

// ParseJSON parses a JSON contract document.
func ParseJSON(src []byte) (*Contract, error) {
	n := len(src)
	buf := C.tpt_input_reserve(C.uintptr_t(max(n, 1)))
	if buf == nil {
		return nil, &Error{Code: ErrNullInput}
	}
	defer C.tpt_input_release(buf, C.uintptr_t(max(n, 1)))
	if n > 0 {
		C.memcpy(unsafe.Pointer(buf), unsafe.Pointer(&src[0]), C.size_t(n))
	}
	h := C.tpt_contract_parse_json(buf, C.uintptr_t(n))
	if h == 0 {
		return nil, lastError()
	}
	return &Contract{h: h}, nil
}

// Verify checks a contract with default solver bounds. A violation is returned
// as *Violation, and a solver refusal as *Error.
func Verify(c *Contract) (*Proof, error) {
	p := C.tpt_verify(c.h)
	if p != 0 {
		return &Proof{h: p}, nil
	}
	if C.tpt_last_error() == ErrViolated {
		return nil, &Violation{Index: int(C.tpt_last_violation_index())}
	}
	return nil, lastError()
}

// ProvenCount reports how many ensures constraints the proof covers.
func (p *Proof) ProvenCount() int {
	return int(C.tpt_proof_proven_count(p.h))
}

// Free releases the contract handle.
func (c *Contract) Free() error {
	if C.tpt_contract_free(c.h) != 0 {
		return &Error{Code: ErrInvalidHandle}
	}
	return nil
}

// Free releases the proof handle.
func (p *Proof) Free() error {
	if C.tpt_proof_free(p.h) != 0 {
		return &Error{Code: ErrInvalidHandle}
	}
	return nil
}
