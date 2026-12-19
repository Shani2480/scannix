/** Millimetre rulers along the top and left of the canvas, following zoom and pan. */
export function Rulers({ view, imgW, imgH, mmPerPx }: { view: { scale: number; x: number; y: number }; imgW: number; imgH: number; mmPerPx: number }) {
  const pxPerMm = view.scale / mmPerPx; // screen px per mm
  // Tick spacing that keeps labels apart: 1, 5, 10, 50 … mm.
  const steps = [1, 2, 5, 10, 20, 50, 100, 200];
  const minor = steps.find((s) => s * pxPerMm >= 6) ?? 200;
  const major = steps.find((s) => s >= minor * 5 && s * pxPerMm >= 48) ?? minor * 10;
  const wMm = imgW * mmPerPx;
  const hMm = imgH * mmPerPx;
  const T = 18;
  const ticks = (len: number) => {
    const out: number[] = [];
    for (let v = 0; v <= len + 1e-6; v += minor) out.push(Math.round(v * 1000) / 1000);
    return out;
  };
  return (
    <div className="pointer-events-none absolute inset-0 overflow-hidden rounded-2xl" aria-hidden>
      <svg className="frost-chrome absolute top-0 left-0 h-[18px] w-full text-muted-foreground">
        {ticks(wMm).map((v) => {
          const x = view.x + v * pxPerMm;
          const isMajor = Math.abs(v / major - Math.round(v / major)) < 1e-6;
          return (
            <g key={v}>
              <line x1={x} x2={x} y1={isMajor ? 4 : 12} y2={T} stroke="currentColor" strokeOpacity={isMajor ? 0.7 : 0.35} />
              {isMajor && (
                <text x={x + 3} y={10} fontSize={9.5} fill="currentColor" className="font-mono">
                  {v}
                </text>
              )}
            </g>
          );
        })}
      </svg>
      <svg className="frost-chrome absolute top-[18px] left-0 h-full w-[18px] text-muted-foreground">
        {ticks(hMm).map((v) => {
          const y = view.y + v * pxPerMm - T;
          const isMajor = Math.abs(v / major - Math.round(v / major)) < 1e-6;
          return (
            <g key={v}>
              <line y1={y} y2={y} x1={isMajor ? 4 : 12} x2={T} stroke="currentColor" strokeOpacity={isMajor ? 0.7 : 0.35} />
              {isMajor && v > 0 && (
                <text x={10} y={y + 3} fontSize={9.5} fill="currentColor" className="font-mono" transform={`rotate(-90 10 ${y + 3})`}>
                  {v}
                </text>
              )}
            </g>
          );
        })}
      </svg>
    </div>
  );
}
