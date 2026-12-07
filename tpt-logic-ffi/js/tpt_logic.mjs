// Typed JavaScript wrapper for the tpt-logic WASM module.
// Build the module first:  cargo build -p tpt-logic-ffi --release --target wasm32-unknown-unknown
// The wrapper only uses the C-ABI exports; no wasm-bindgen is required.

/** Error codes returned by tpt_last_error(). */
export const ErrorCode = Object.freeze({
  OK: 0,
  SYNTAX: 1,
  SCHEMA: 2,
  MALICIOUS: 3,
  VIOLATED: 4,
  SOLVER_LIMIT: 5,
  INVALID_CONTRACT: 6,
  INVALID_HANDLE: 7,
  NULL_INPUT: 8,
});

/** Raised when the gate refuses to parse, verify or free something. */
export class TptLogicError extends Error {
  /** @param {number} code one of ErrorCode */
  constructor(code, message) {
    super(message ?? `tpt-logic error code ${code}`);
    this.name = 'TptLogicError';
    this.code = code;
  }
}

const encoder = new TextEncoder();

/**
 * Handle to a parsed contract. Opaque; free it with gate.freeContract().
 * @typedef {bigint} ContractHandle
 */
/**
 * Handle to a proof. Opaque; free it with gate.freeProof().
 * @typedef {bigint} ProofHandle
 */
/**
 * @typedef {{ ok: true, proof: ProofHandle, provenCount: number, steps: number }
 *          | { ok: false, code: number, violatedIndex: number }} VerifyResult
 */

export class TptLogic {
  /** @param {WebAssembly.Exports} exports */
  constructor(exports) {
    this.x = exports;
    const abi = exports.tpt_logic_abi_version();
    if (abi !== 1) throw new Error(`unsupported tpt-logic ABI version ${abi}`);
  }

  /**
   * Instantiates the module from raw bytes, a fetched Response, or a Node Buffer.
   * @param {BufferSource | Response} source
   * @returns {Promise<TptLogic>}
   */
  static async load(source) {
    const instance =
      source instanceof Response
        ? await WebAssembly.instantiateStreaming(source, {})
        : await WebAssembly.instantiate(source, {});
    return new TptLogic(instance.instance ? instance.instance.exports : instance.exports);
  }

  /** Copies text into module memory, runs fn(ptr, len), then releases the buffer. */
  #withInput(text, fn) {
    const bytes = encoder.encode(text);
    const len = bytes.length;
    const ptr = this.x.tpt_input_reserve(Math.max(len, 1));
    if (ptr === 0) throw new TptLogicError(ErrorCode.NULL_INPUT, 'could not reserve input buffer');
    try {
      new Uint8Array(this.x.memory.buffer, ptr, len).set(bytes);
      return fn(ptr, len);
    } finally {
      this.x.tpt_input_release(ptr, Math.max(len, 1));
    }
  }

  #lastError() {
    return this.x.tpt_last_error();
  }

  /**
   * Parses a JSON contract document.
   * @param {string} text
   * @returns {ContractHandle}
   */
  parseContract(text) {
    const h = this.#withInput(text, (ptr, len) => this.x.tpt_contract_parse_json(ptr, len));
    if (h === 0n) throw new TptLogicError(this.#lastError());
    return h;
  }

  /**
   * Parses natural-language bounds, e.g. "diagnosis_confidence >= 0.95; data_origin == 1".
   * @param {string} text
   * @returns {ContractHandle}
   */
  parseNatural(text) {
    const h = this.#withInput(text, (ptr, len) => this.x.tpt_contract_parse_natural(ptr, len));
    if (h === 0n) throw new TptLogicError(this.#lastError());
    return h;
  }

  /**
   * Verifies a contract. A refusal (violation, limit, invalid contract) is a
   * result, not an exception, so callers can branch on it.
   * @param {ContractHandle} contract
   * @returns {VerifyResult}
   */
  verify(contract) {
    const proof = this.x.tpt_verify(contract);
    if (proof !== 0n) {
      return {
        ok: true,
        proof,
        provenCount: Number(this.x.tpt_proof_proven_count(proof)),
        steps: Number(this.x.tpt_proof_steps(proof)),
      };
    }
    return {
      ok: false,
      code: this.#lastError(),
      violatedIndex: Number(this.x.tpt_last_violation_index()),
    };
  }

  /** @param {ContractHandle} contract */
  freeContract(contract) {
    if (this.x.tpt_contract_free(contract) !== 0) throw new TptLogicError(ErrorCode.INVALID_HANDLE);
  }

  /** @param {ProofHandle} proof */
  freeProof(proof) {
    if (this.x.tpt_proof_free(proof) !== 0) throw new TptLogicError(ErrorCode.INVALID_HANDLE);
  }
}
