/** Absolute on POSIX (/x), Windows drive (C:\x, C:/x) or UNC (\\host\share). */
export const isAbsolutePath = (p: string) => /^(\/|[A-Za-z]:[\\/]|\\\\)/.test(p);
