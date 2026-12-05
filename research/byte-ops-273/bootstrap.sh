set -eu
p=$PWD
mkdir -p deb sys
(cd deb && apt-get download gcc-14-x86-64-linux-gnu cpp-14-x86-64-linux-gnu binutils-x86-64-linux-gnu libctf0 libctf-nobfd0 libbinutils libsframe1 libgcc-14-dev libc6-dev libisl23 libmpc3 libmpfr6 linux-libc-dev >../apt.log 2>&1 && for a in *.deb; do dpkg-deb -x "$a" ../sys; done) &
job=$!
export CARGO_HOME="$p/cargo" RUSTUP_HOME="$p/rustup" PATH="$p/cargo/bin:$PATH"
curl -fsSL --retry 2 https://sh.rustup.rs -o rustup-init.sh
sh rustup-init.sh -y --no-modify-path --profile minimal --default-toolchain 1.100.0
wait "$job"
cat > cc <<EOF
#!/bin/sh
export LD_LIBRARY_PATH="$p/sys/usr/lib/x86_64-linux-gnu"
exec "$p/sys/usr/bin/x86_64-linux-gnu-gcc-14" -B"$p/sys/usr/bin/" -B"$p/sys/usr/lib/x86_64-linux-gnu/" -L"$p/sys/usr/lib/x86_64-linux-gnu" "\$@"
EOF
chmod +x cc
ln -s x86_64-linux-gnu-as sys/usr/bin/as
ln -s x86_64-linux-gnu-ld sys/usr/bin/ld
rustc -vV
touch boot-done
