import { useState } from "react";

/**
 * A picture from `public/art`. These are generated separately and
 * arrive one by one, so a missing file leaves the layout as it is, with no broken-image sign.
 */
export function Art({ name, className }: { name: string; className?: string }) {
  const [missing, setMissing] = useState(false);
  if (missing) return null;
  return <img className={className} src={`/art/${name}`} alt="" draggable={false} onError={() => setMissing(true)} />;
}
