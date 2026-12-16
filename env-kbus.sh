# Source this file in Bash before building for the PFC200 G2.
if [[ -v RUSTFLAGS || -v CARGO_ENCODED_RUSTFLAGS ]]; then
    echo "Unset RUSTFLAGS and CARGO_ENCODED_RUSTFLAGS first. They override the K-Bus target flags." >&2
    return 1
fi

pfc_project=$(realpath "$(dirname "${BASH_SOURCE[0]}")/../pfc-firmware-sdk-G2/ptxproj") || return 1
pfc_sdk=/opt/ybp-glibc-x86_64-wago-toolchain-03.00.05/cortexa8hf-neon-wago-arm-toolchain
pfc_bin="$pfc_sdk/sysroots/x86_64-pokysdk-linux/usr/bin/arm-poky-linux-gnueabi"
pfc_sysroot="$pfc_sdk/sysroots/cortexa8hf-neon-poky-linux-gnueabi"
pfc_lib="$pfc_project/platform-wago-pfcXXX/sysroot-target/usr/lib"
for pfc_file in "$pfc_bin/arm-poky-linux-gnueabi-gcc" "$pfc_bin/arm-poky-linux-gnueabi-ar" \
    "$pfc_sysroot/usr/lib/libc.so" "$pfc_lib/libdal.so"; do
    if [[ ! -f "$pfc_file" ]]; then
        echo "Missing FW32 build dependency: $pfc_file" >&2
        return 1
    fi
done

# Scope the cross compiler to ARM so Cargo's host tools use the host compiler.
export PTXPROJ_PATH="$pfc_project"
export CARGO_BUILD_TARGET=armv7-unknown-linux-gnueabihf
if [[ ":$PATH:" != *":$pfc_bin:"* ]]; then
    export PATH="$pfc_bin:$PATH"
fi
export CC_armv7_unknown_linux_gnueabihf=arm-poky-linux-gnueabi-gcc
export AR_armv7_unknown_linux_gnueabihf=arm-poky-linux-gnueabi-ar
export CFLAGS_armv7_unknown_linux_gnueabihf="--sysroot=$pfc_sysroot -mcpu=cortex-a8 -mfpu=neon -mfloat-abi=hard -D_TIME_BITS=64 -D_FILE_OFFSET_BITS=64"
export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABIHF_RUSTFLAGS="\
--cfg kbus_hardware \
-C link-arg=--sysroot=$pfc_sysroot \
-C link-arg=-mcpu=cortex-a8 -C link-arg=-mfpu=neon -C link-arg=-mfloat-abi=hard \
-C link-arg=-Wl,-rpath-link,$pfc_lib"
unset pfc_project pfc_sdk pfc_bin pfc_sysroot pfc_lib pfc_file
