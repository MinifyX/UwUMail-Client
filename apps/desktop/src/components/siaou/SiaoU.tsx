import type { ReactNode } from "react";

/**
 * 小悠 (SiaoU), UUMail's calm envelope mascot — the resting envelope with a little sun from
 * brand/uumail-app-icon.svg, with a face for the playful scenes and cameos. No cat ears, no pink:
 * it is the UUMail mark, drawn on the same 512 grid and re-coloured for a green palette.
 */
export const SIAOU = {
  ink: "#0E6B54",
  body: "#D7F0E6",
  paper: "#FFFFFF",
  flap: "#BFE6D4",
  blush: "#F2A93B",
  blushSolid: "#F2A93B",
  star: "#FFD98A",
  tear: "#9ED8FF",
  lilac: "#CDB8FF",
  violet: "#A78BFA",
  mint: "#B9F0D0",
  sky: "#BDE6FF",
  kraft: "#F2C58F",
  kraftLight: "#F8DDB8",
  kraftDark: "#E3AE6F",
  cloud: "#ECE6F4",
  tile: "#F2FBF7",
  led: "#6EE7B0",
} as const;

/** @deprecated internal alias; the palette is now the UUMail green set. */
export const NYU = SIAOU;

export type SiaoUMood = "uwu" | "happy" | "cheer" | "sparkle" | "sad" | "puzzled" | "sleepy";

/** The sticker's white die-cut edge, kept for scenes and cameos on any background. */
export function Sticker({ edge, children }: { edge: number; children: ReactNode }) {
  return (
    <g>
      <g fill="#FFFFFF" stroke="#FFFFFF" strokeWidth={edge} strokeLinejoin="round">
        {children}
      </g>
      {children}
    </g>
  );
}

const line = { fill: "none", stroke: SIAOU.ink, strokeWidth: 14 } as const;

const EYES: Record<SiaoUMood, ReactNode> = {
  uwu: (
    <g {...line}>
      <path d="M210 194 v4 a12 12 0 0 0 24 0 v-4" />
      <path d="M278 194 v4 a12 12 0 0 0 24 0 v-4" />
    </g>
  ),
  sleepy: (
    <g {...line}>
      <path d="M208 202 q14 10 28 0" />
      <path d="M276 202 q14 10 28 0" />
    </g>
  ),
  happy: (
    <g>
      <g fill={SIAOU.ink}>
        <ellipse cx="222" cy="202" rx="10" ry="13" />
        <ellipse cx="290" cy="202" rx="10" ry="13" />
      </g>
      <g fill={SIAOU.paper}>
        <circle cx="226" cy="196" r="4" />
        <circle cx="294" cy="196" r="4" />
      </g>
    </g>
  ),
  cheer: (
    <g {...line}>
      <path d="M212 190 L231 201 L212 212" />
      <path d="M300 190 L281 201 L300 212" />
    </g>
  ),
  sparkle: (
    <g fill={SIAOU.star} stroke={SIAOU.ink} strokeWidth={5}>
      <path d="M222 184 Q225 199 240 202 Q225 205 222 220 Q219 205 204 202 Q219 199 222 184Z" />
      <path d="M290 184 Q293 199 308 202 Q293 205 290 220 Q287 205 272 202 Q287 199 290 184Z" />
    </g>
  ),
  sad: (
    <g>
      <g {...line}>
        <path d="M208 208 q14 -12 28 0" />
        <path d="M276 208 q14 -12 28 0" />
      </g>
      <g fill={SIAOU.tear} stroke={SIAOU.ink} strokeWidth={5}>
        <path d="M214 214 q-8 12 0 17 q8 -5 0 -17Z" />
        <path d="M298 214 q-8 12 0 17 q8 -5 0 -17Z" />
      </g>
    </g>
  ),
  puzzled: (
    <g fill={SIAOU.ink}>
      <circle cx="222" cy="202" r="8" />
      <circle cx="290" cy="202" r="8" />
    </g>
  ),
};

const W_MOUTH = <path d="M236 230 q10 13 20 0 q10 13 20 0" {...line} />;

const MOUTHS: Record<SiaoUMood, ReactNode> = {
  uwu: W_MOUTH,
  happy: W_MOUTH,
  sparkle: W_MOUTH,
  sleepy: <path d="M244 234 q6 8 12 0 q6 8 12 0" {...line} strokeWidth={12} />,
  cheer: (
    <g>
      <path d="M238 226 Q256 258 274 226 Z" fill={SIAOU.ink} stroke={SIAOU.ink} strokeWidth={10} />
      <ellipse cx="256" cy="242" rx="8" ry="5" fill={SIAOU.blush} />
    </g>
  ),
  sad: <path d="M240 242 Q256 228 272 242" {...line} strokeWidth={12} />,
  puzzled: (
    <g>
      <path d="M242 236 q7 -6 14 0 q7 6 14 0" {...line} strokeWidth={11} />
      <path d="M350 180 q-10 14 0 21 q10 -7 0 -21Z" fill={SIAOU.tear} stroke={SIAOU.ink} strokeWidth={5} />
    </g>
  ),
};

/** A little paper envelope "hand" in 小悠's own coordinates. */
export function Paw({ x, y, className }: { x: number; y: number; className?: string }) {
  return (
    <g className={className}>
      <ellipse cx={x} cy={y} rx="30" ry="25" fill={SIAOU.body} stroke={SIAOU.ink} strokeWidth={14} />
      <path d={`M${x - 8} ${y + 4} v10 M${x + 8} ${y + 4} v10`} fill="none" stroke={SIAOU.ink} strokeWidth={8} />
    </g>
  );
}

interface SiaoUProps {
  mood?: SiaoUMood;
  x?: number;
  y?: number;
  scale?: number;
  tilt?: number;
  behind?: ReactNode;
  front?: ReactNode;
}

/** 小悠 (SiaoU), the UUMail envelope mascot: the flap is the face, a small sun rests on top. */
export function SiaoU({ mood = "uwu", x = 256, y = 265, scale = 1, tilt = 0, behind, front }: SiaoUProps) {
  return (
    <g
      transform={`translate(${x} ${y}) rotate(${tilt}) scale(${scale}) translate(-256 -265)`}
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <Sticker edge={44}>
        {behind}
        {/* the resting envelope: back, letter, sun, front flap */}
        <path
          d="M104 206 L104 354 Q104 378 128 378 H384 Q408 378 408 354 V206 L278 300 Q256 315 234 300 Z"
          fill={SIAOU.body}
          stroke={SIAOU.ink}
          strokeWidth={14}
        />
        <rect x="142" y="168" width="240" height="126" rx="18" fill={SIAOU.paper} stroke={SIAOU.ink} strokeWidth={14} />
        <path d="M150 234 H250 M274 234 H362" stroke={SIAOU.blushSolid} strokeWidth={13} />
        <path d="M150 264 H330" stroke={SIAOU.ink} strokeWidth={10} opacity={0.6} />
        <path d="M104 206 L234 300 Q256 315 278 300 L408 206" fill="none" stroke={SIAOU.ink} strokeWidth={14} />
        <circle cx="404" cy="120" r="30" fill={SIAOU.star} stroke={SIAOU.ink} strokeWidth={10} />
        <g transform="translate(256 216) scale(1.05) translate(-256 -216)">
          {mood !== "puzzled" && (
            <g fill={SIAOU.blush} opacity={0.55}>
              <ellipse cx="194" cy="238" rx="15" ry="8.5" />
              <ellipse cx="318" cy="238" rx="15" ry="8.5" />
            </g>
          )}
          <g className={mood === "sleepy" ? undefined : "siaou-eyes"}>{EYES[mood]}</g>
          {MOUTHS[mood]}
        </g>
        {front}
      </Sticker>
    </g>
  );
}
