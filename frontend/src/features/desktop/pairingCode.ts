// Matches the gateway's PAIRING_CODE_PREFIX plus 32 bytes encoded as lowercase hex.
export function validPairingCode(value: string) {
  return /^agbpair_[0-9a-f]{64}$/.test(value.trim());
}
