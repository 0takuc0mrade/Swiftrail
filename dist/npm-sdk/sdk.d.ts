/* tslint:disable */
/* eslint-disable */

export class ArbitrumCheckout {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Initiates the checkout process: connects wallet, signs a permit, and sends to relayer.
     */
    checkout(user_address_str: string, recipient_str: string, amount_str: string): Promise<any>;
    /**
     * Connects the user's wallet and returns their address.
     */
    connect_wallet(): Promise<any>;
    constructor(relayer_url: string, contract_address: string, usdc_address: string);
}

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_arbitrumcheckout_free: (a: number, b: number) => void;
    readonly arbitrumcheckout_checkout: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => number;
    readonly arbitrumcheckout_connect_wallet: (a: number) => number;
    readonly arbitrumcheckout_new: (a: number, b: number, c: number, d: number, e: number, f: number) => number;
    readonly __wasm_bindgen_func_elem_1475: (a: number, b: number) => void;
    readonly __wasm_bindgen_func_elem_1568: (a: number, b: number, c: number, d: number) => void;
    readonly __wasm_bindgen_func_elem_1490: (a: number, b: number, c: number) => void;
    readonly __wbindgen_export: (a: number, b: number) => number;
    readonly __wbindgen_export2: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_export3: (a: number) => void;
    readonly __wbindgen_export4: (a: number, b: number, c: number) => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
