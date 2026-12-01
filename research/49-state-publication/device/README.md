# Guest regular-file atomic-write qualification

Run on 2026-12-01 on the experiment's ext4 workspace volume. The mounted source was /dev/vdb, device 254:16. Kernel 6.18.64, x86_64, GCC 14.2.0. The probe created a private regular file, initialized and synchronized its data and directory, wrote one aligned 4 KiB vector to offset zero using a separate O_DIRECT descriptor, checked all bytes of each readback, and removed the file. It did not access a raw block device. Directory initialization and cleanup synchronizations are outside the observed write calls.

From this directory, run on the filesystem to be qualified with a writable scratch directory as the argument:

```sh
cc -std=c11 -O2 -Wall -Wextra -Werror atomic_file.c -o /tmp/nazo-atomic-file
/tmp/nazo-atomic-file /path/to/scratch
```

The requested STATX_WRITE_ATOMIC bit was returned. The attribute was recognized in stx_attributes_mask but clear in stx_attributes. Minimum and maximum atomic unit and maximum segment count were all zero. O_DIRECT required 512-byte memory and offset alignment. On a 4096-byte-aligned buffer, direct RWF_DSYNC and RWF_SYNC returned 4096 with exact readback. RWF_ATOMIC combined with RWF_DSYNC returned -1 with EOPNOTSUPP (95). Successful synchronized ordinary writes establish API availability. No timing, physical failure-domain, power-cut, media corruption, or physical atomicity claims follow. The newer RWF_ATOMIC path is ineligible on this tested regular file.

Linux describes ext4's device and filesystem prerequisites, per-file statx fields and write constraints. The Linux man-pages authors document the separate synchronized I/O requirement. SQLite's designers state assumptions separating sectors, ordering, power-safe overwrite and exterior corruption; SQLite is an example of a crash model, not evidence of what this guest implements.

- [Linux ext4 atomic writes](https://www.kernel.org/doc/html/latest/filesystems/ext4/atomic_writes.html)
- [Linux man-pages, pwritev2](https://man7.org/linux/man-pages/man2/pwritev2.2.html)
- [SQLite atomic commit, hardware assumptions](https://www.sqlite.org/atomiccommit.html#hardware_assumptions)
