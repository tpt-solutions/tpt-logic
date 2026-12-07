// Smoke test for the WASM build. Run from this directory:
//   node smoke.mjs
// Expects the module at ../../target/wasm32-unknown-unknown/release/tpt_logic_ffi.wasm
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import assert from 'node:assert/strict';
import { TptLogic, TptLogicError, ErrorCode } from './tpt_logic.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const wasm = readFileSync(join(here, '../../target/wasm32-unknown-unknown/release/tpt_logic_ffi.wasm'));
const gate = await TptLogic.load(wasm);

const wedge = readFileSync(join(here, '../../contracts/healthcare_nz_data_sovereignty.contract'), 'utf8');

// Contract with C1 and C2, but the observed output is only guaranteed to be 0.94 -> C1 fails.
const c = gate.parseContract(wedge);
const verdict = gate.verify(c);
assert.equal(verdict.ok, false);
assert.equal(verdict.code, ErrorCode.VIOLATED);
assert.equal(verdict.violatedIndex, 0, 'C1 is the first ensures constraint');
gate.freeContract(c);

// Natural language prompt, proven against a required observation.
const observed = gate.parseNatural('diagnosis_confidence == 0.96');
const cnl = gate.parseNatural('diagnosis_confidence >= 0.95');
const merged = gate.parseContract(
  '{"requires":[{"terms":[{"coeff":"1","var":"diagnosis_confidence"}],"constant":"-0.96","op":"=="}],' +
  '"ensures":[{"label":"C1","terms":[{"coeff":"1","var":"diagnosis_confidence"}],"constant":"-0.95","op":">="}]}'
);
const ok = gate.verify(merged);
assert.equal(ok.ok, true);
assert.equal(ok.provenCount, 1);
gate.freeProof(ok.proof);
assert.throws(() => gate.freeProof(ok.proof), TptLogicError, 'double free must be refused');
gate.freeContract(merged);
gate.freeContract(observed);
gate.freeContract(cnl);

// Malformed and adversarial input map to explicit codes.
assert.throws(() => gate.parseContract('{"ensures": ['), (e) => e.code === ErrorCode.SYNTAX);
assert.throws(() => gate.parseContract('{"a":1,"a":2}'), (e) => e.code === ErrorCode.MALICIOUS);
assert.throws(() => gate.parseContract(''), (e) => e.code === ErrorCode.SYNTAX);

console.log('tpt-logic WASM smoke test: all checks passed');
