#!/bin/bash

OVMF_CODE=/usr/share/edk2-ovmf/x64/OVMF.4m.fd
EFI=target/x86_64-unknown-uefi/release/hex-puzzle-efi.efi

if [ ! -f "$OVMF_CODE" ]; then
  echo "OVMF_CODE file not found at $OVMF_CODE"
  exit 1
fi

uefi-run \
  -b ~/OVMF.4m.fd \
  target/x86_64-unknown-uefi/release/hex-puzzle-efi.efi \
  -- \
  -serial mon:stdio \
  -device virtio-rng-pci


