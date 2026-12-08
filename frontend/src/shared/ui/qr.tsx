import { cn } from "@evinvest/uikit";
import { encode } from "uqr";

/** `text` as a QR code, black on white whatever the theme: a camera reads dark modules on a light ground. */
export function Qr({ text, className }: { text: string; className?: string }) {
  const { data, size } = encode(text, { border: 2 });
  const modules = data.flatMap((row, y) => row.map((dark, x) => (dark ? `M${x} ${y}h1v1h-1z` : ""))).join("");
  return (
    <div role="img" aria-label={text} className={cn("bg-white", className)}>
      <svg viewBox={`0 0 ${size} ${size}`} shapeRendering="crispEdges" className="block size-full" aria-hidden>
        <path d={modules} fill="black" />
      </svg>
    </div>
  );
}
