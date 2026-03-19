// Just enough wasi_snapshot_preview1 for filter plugins, deny-by-default.
// There is no filesystem in here at all: path_open and friends fail, and
// nothing is preopened. Env and clocks only show what was granted.

const ERRNO_SUCCESS = 0;
const ERRNO_BADF = 8;
const ERRNO_INVAL = 28;
const ERRNO_NOSYS = 52;

export const WASI_MODULE = "wasi_snapshot_preview1";
const STDERR_CAPACITY = 64 * 1024;

export class WasiExit extends Error {
  constructor(readonly code: number) {
    super(`plugin called proc_exit(${code})`);
  }
}

export interface WasiOptions {
  env?: Record<string, string>;
  /** real clocks; otherwise frozen at the epoch */
  clock?: boolean;
}

export class Wasi {
  memory: WebAssembly.Memory | null = null;
  private stderrChunks: Uint8Array[] = [];
  private stderrLen = 0;
  private readonly env: Uint8Array[];

  constructor(private readonly opts: WasiOptions = {}) {
    const enc = new TextEncoder();
    this.env = Object.entries(opts.env ?? {}).map(([k, v]) => enc.encode(`${k}=${v}\0`));
  }

  get stderr(): string {
    const all = new Uint8Array(this.stderrLen);
    let off = 0;
    for (const c of this.stderrChunks) {
      all.set(c, off);
      off += c.length;
    }
    return new TextDecoder().decode(all);
  }

  private view(): DataView {
    if (!this.memory) throw new Error("wasi: memory not attached");
    return new DataView(this.memory.buffer);
  }

  private bytes(): Uint8Array {
    return new Uint8Array(this.memory!.buffer);
  }

  /** Import object for a module: our functions, ENOSYS for anything else it wants. */
  imports(module: WebAssembly.Module): WebAssembly.Imports {
    const impl = this.functions();
    const ns: Record<string, (...args: never[]) => number | void> = {};
    for (const imp of WebAssembly.Module.imports(module)) {
      if (imp.module !== WASI_MODULE || imp.kind !== "function") continue;
      ns[imp.name] = impl[imp.name] ?? (() => ERRNO_NOSYS);
    }
    return { [WASI_MODULE]: ns };
  }

  private functions(): Record<string, (...args: never[]) => number | void> {
    return {
      args_sizes_get: (argc: number, size: number) => {
        this.view().setUint32(argc, 0, true);
        this.view().setUint32(size, 0, true);
        return ERRNO_SUCCESS;
      },
      args_get: () => ERRNO_SUCCESS,
      environ_sizes_get: (count: number, size: number) => {
        this.view().setUint32(count, this.env.length, true);
        this.view().setUint32(size, this.env.reduce((n, e) => n + e.length, 0), true);
        return ERRNO_SUCCESS;
      },
      environ_get: (ptrs: number, buf: number) => {
        const v = this.view();
        let off = buf;
        this.env.forEach((e, i) => {
          v.setUint32(ptrs + i * 4, off, true);
          this.bytes().set(e, off);
          off += e.length;
        });
        return ERRNO_SUCCESS;
      },
      clock_res_get: (_id: number, out: number) => {
        this.view().setBigUint64(out, this.opts.clock ? 1_000_000n : 1_000_000_000n, true);
        return ERRNO_SUCCESS;
      },
      clock_time_get: (id: number, _precision: bigint, out: number) => {
        let ns = 0n;
        if (this.opts.clock) {
          ns = id === 0 ? BigInt(Date.now()) * 1_000_000n : BigInt(Math.round(performance.now() * 1e6));
        }
        this.view().setBigUint64(out, ns, true);
        return ERRNO_SUCCESS;
      },
      fd_write: (fd: number, iovs: number, iovsLen: number, nwritten: number) => {
        if (fd !== 1 && fd !== 2) return ERRNO_BADF;
        const v = this.view();
        let total = 0;
        for (let i = 0; i < iovsLen; i++) {
          const ptr = v.getUint32(iovs + i * 8, true);
          const len = v.getUint32(iovs + i * 8 + 4, true);
          // stdout is dropped, stderr kept up to a limit (like the rust host)
          if (fd === 2 && this.stderrLen < STDERR_CAPACITY) {
            const take = Math.min(len, STDERR_CAPACITY - this.stderrLen);
            // slice, not subarray: memory.buffer can be replaced by a grow
            this.stderrChunks.push(this.bytes().slice(ptr, ptr + take));
            this.stderrLen += take;
          }
          total += len;
        }
        v.setUint32(nwritten, total, true);
        return ERRNO_SUCCESS;
      },
      fd_prestat_get: () => ERRNO_BADF,
      fd_prestat_dir_name: () => ERRNO_BADF,
      fd_close: () => ERRNO_BADF,
      fd_read: () => ERRNO_BADF,
      fd_seek: () => ERRNO_BADF,
      path_open: () => ERRNO_BADF,
      random_get: (buf: number, len: number) => {
        if (len > 65536) return ERRNO_INVAL;
        crypto.getRandomValues(this.bytes().subarray(buf, buf + len));
        return ERRNO_SUCCESS;
      },
      sched_yield: () => ERRNO_SUCCESS,
      // no sleeping, same as the rust host
      poll_oneoff: () => ERRNO_NOSYS,
      proc_exit: (code: number) => {
        throw new WasiExit(code);
      },
    };
  }
}
