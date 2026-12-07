// Type declarations for js/tpt_logic.mjs.

export declare const ErrorCode: Readonly<{
  OK: 0;
  SYNTAX: 1;
  SCHEMA: 2;
  MALICIOUS: 3;
  VIOLATED: 4;
  SOLVER_LIMIT: 5;
  INVALID_CONTRACT: 6;
  INVALID_HANDLE: 7;
  NULL_INPUT: 8;
}>;

export type ErrorCodeValue = (typeof ErrorCode)[keyof typeof ErrorCode];

export declare class TptLogicError extends Error {
  readonly code: number;
  constructor(code: number, message?: string);
}

export type ContractHandle = bigint;
export type ProofHandle = bigint;

export type VerifyResult =
  | { ok: true; proof: ProofHandle; provenCount: number; steps: number }
  | { ok: false; code: number; violatedIndex: number };

export declare class TptLogic {
  static load(source: BufferSource | Response): Promise<TptLogic>;
  parseContract(text: string): ContractHandle;
  parseNatural(text: string): ContractHandle;
  verify(contract: ContractHandle): VerifyResult;
  freeContract(contract: ContractHandle): void;
  freeProof(proof: ProofHandle): void;
}
