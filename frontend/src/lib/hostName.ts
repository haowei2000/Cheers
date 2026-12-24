export function hostDisplayName(deviceName: string | null | undefined, hostId: string, pending = false): string {
  const name = deviceName?.trim();
  if (name && !["unnamed terminal", "unknown", "unnamed"].includes(name.toLowerCase())) return name;
  return `${pending ? "Pending host" : "Host"} ${hostId.slice(0, 8)}`;
}
