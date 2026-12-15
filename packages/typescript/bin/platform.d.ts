/** Node's `process.platform` and `process.arch`, and whether Linux's C library is musl */
export interface Platform {
  platform: string;
  arch: string;
  musl: boolean;
}

export declare const binaryPackage: (platform: string, arch: string) => string;

export declare const binaryPath: (platform: Platform, published: readonly string[]) => string | undefined;
