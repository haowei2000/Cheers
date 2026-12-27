export function hostDisplayName(deviceName: string | null | undefined, hostId: string): string {
  const name = deviceName?.trim();
  if (name && !["unnamed terminal", "unknown", "unnamed"].includes(name.toLowerCase())) return name;
  return `Host ${hostId.slice(0, 8)}`;
}
