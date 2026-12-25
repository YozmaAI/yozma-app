import { useId } from "react";

/*
 * The setup's own drawings, in the Hub's four colours. They stay the same in the dark: each stands on
 * its own paper. Nothing in them is needed to understand a step, so they are hidden from readers.
 */
const INK = "#111111";
const GREEN = "#1e4d38";
const LIFT = "#27604a";
const CLAY = "#d96b43";
const PAPER = "#fdfbf7";
const SAND = "#efd9c4";
const SKIN = "#f3cfae";
const MIST = "#cddad1";

const line = { stroke: INK, strokeWidth: 3, strokeLinecap: "round", strokeLinejoin: "round" } as const;

function Drawing({ children, name, box = "0 0 400 320" }: { children: React.ReactNode; name: string; box?: string }) {
  return (
    <svg className={`drawing ${name}`} viewBox={box} fill="none" aria-hidden="true">
      {children}
    </svg>
  );
}

function Cup({ x, y, turn, fill }: { x: number; y: number; turn: number; fill: string }) {
  return (
    <g transform={`translate(${x} ${y}) rotate(${turn})`}>
      <path d="M-35 -44 L35 -44 L25 42 Q0 50 -25 42 Z" fill={fill} {...line} />
      <path d="M-31.5 -14 L31.5 -14 L28.5 12 L-28.5 12 Z" fill={PAPER} {...line} />
      <path d="M-20 3 q5 -9 10 0 t10 0 t10 0 t10 0" {...line} strokeWidth={2.4} />
      <ellipse cy={-44} rx={35} ry={10.5} fill={PAPER} {...line} />
      <ellipse cy={-43} rx={27} ry={6.5} fill={INK} opacity={0.16} />
    </g>
  );
}

/** Two cups on a string: where did you hear of us? */
export function StringPhone() {
  return (
    <Drawing name="string-phone">
      <path className="draw" pathLength={1} d="M118 214 C168 262 214 268 214 218 C214 176 160 178 166 214 C172 256 262 214 286 128" stroke={CLAY} strokeWidth={4} strokeLinecap="round" />
      <Cup x={78} y={196} turn={-68} fill={GREEN} />
      <Cup x={316} y={98} turn={52} fill={CLAY} />
      <g className="waves" {...line}>
        <path d="M21 158 q-11 14 -8 32" />
        <path d="M8 146 q-17 22 -12 52" opacity={0.45} />
        <path d="M372 52 q12 14 9 33" />
        <path d="M388 40 q18 22 13 55" opacity={0.45} />
      </g>
      <g className="bob">
        <path d="M172 42 h78 a16 16 0 0 1 16 16 v26 a16 16 0 0 1 -16 16 h-42 l-18 17 v-17 h-18 a16 16 0 0 1 -16 -16 v-26 a16 16 0 0 1 16 -16 z" fill={PAPER} {...line} />
        <path d="M178 73 q7 -14 14 0 t14 0 t14 0 t14 0" stroke={GREEN} strokeWidth={3.4} strokeLinecap="round" />
      </g>
    </Drawing>
  );
}

function Card({ x, y, turn, tint, bubble, children, delay }: { x: number; y: number; turn: number; tint: string; bubble: [number, number]; children: React.ReactNode; delay: number }) {
  const clip = useId();
  return (
    <g transform={`translate(${x} ${y}) rotate(${turn})`}>
      <g className="deal" style={{ animationDelay: `${delay}ms` }}>
        <rect x={-62} y={-76} width={124} height={152} rx={3} fill={PAPER} {...line} />
        <clipPath id={clip}>
          <rect x={-51} y={-65} width={102} height={104} />
        </clipPath>
        <rect x={-51} y={-65} width={102} height={104} fill={tint} />
        <g clipPath={`url(#${clip})`}>{children}</g>
        <rect x={-51} y={-65} width={102} height={104} {...line} />
        <g transform={`translate(${bubble[0]} ${bubble[1]})`}>
          <path d="M-22 -13 h44 a11 11 0 0 1 11 11 v4 a11 11 0 0 1 -11 11 h-28 l-10 9 v-9 h-6 a11 11 0 0 1 -11 -11 v-4 a11 11 0 0 1 11 -11 z" fill={CLAY} {...line} strokeWidth={2.4} />
          <path d="M-15 2 q4 -8 7.5 0 t7.5 0 t7.5 0 t7.5 0" stroke={INK} strokeWidth={2.4} strokeLinecap="round" />
        </g>
      </g>
    </g>
  );
}

const Face = ({ children }: { children?: React.ReactNode }) => (
  <>
    <path d="M-7 14 v17 h14 v-17" fill={SKIN} {...line} strokeWidth={2.4} />
    <path d="M-19 -10 q0 -21 19 -21 t19 21 v9 q0 21 -19 21 t-19 -21 z" fill={SKIN} {...line} strokeWidth={2.4} />
    <circle cx={-7.5} cy={-5} r={1.9} fill={INK} />
    <circle cx={7.5} cy={-5} r={1.9} fill={INK} />
    <path d="M-6 8 q6 6 12 0" {...line} strokeWidth={2.2} />
    {children}
  </>
);

/** Three people at three kinds of work. */
export function Colleagues() {
  return (
    <Drawing name="colleagues">
      <Card x={92} y={150} turn={-9} tint={MIST} bubble={[-36, -50]} delay={0}>
        <path d="M-46 52 q4 -30 32 -31 h28 q28 1 32 31 z" fill={GREEN} {...line} strokeWidth={2.4} />
        <path d="M-9 21 l9 11 l9 -11" fill={PAPER} {...line} strokeWidth={2.4} />
        <Face>
          <path d="M-21 -17 l3 -20 q18 -7 36 0 l3 20 q-21 -7 -42 0 z" fill={INK} {...line} strokeWidth={2.4} />
          <path d="M-11 -22 q2 -9 7 -8 M4 -30 q6 0 6 8" stroke={PAPER} strokeWidth={2.4} strokeLinecap="round" />
          <circle cy={-25} r={2} fill={PAPER} />
        </Face>
      </Card>
      <Card x={310} y={150} turn={10} tint={SAND} bubble={[37, -50]} delay={160}>
        <path d="M-46 52 q4 -30 32 -31 h28 q28 1 32 31 z" fill={PAPER} {...line} strokeWidth={2.4} />
        <path d="M0 24 l-6 8 l6 22 l6 -22 z" fill={CLAY} {...line} strokeWidth={2.2} />
        <Face>
          <path d="M-20 -8 q-4 -28 20 -27 q24 -1 20 27 q-5 -13 -14 -14 q-14 3 -26 14 z" fill={INK} {...line} strokeWidth={2.4} />
          <circle cx={-7.5} cy={-4} r={6.6} {...line} strokeWidth={2} />
          <circle cx={7.5} cy={-4} r={6.6} {...line} strokeWidth={2} />
        </Face>
      </Card>
      <Card x={201} y={172} turn={1.5} tint={PAPER} bubble={[39, -50]} delay={80}>
        <path d="M-25 -14 q-2 -23 25 -23 t25 23 v46 q-25 10 -50 0 z" fill="#4a2f22" {...line} strokeWidth={2.4} />
        <path d="M-46 52 q4 -30 32 -31 h28 q28 1 32 31 z" fill={CLAY} {...line} strokeWidth={2.4} />
        <path d="M-12 21 q12 13 24 0" fill={SKIN} {...line} strokeWidth={2.4} />
        <Face>
          <path d="M-20 -6 q3 -25 20 -25 t20 25 q-8 -3 -13 -14 q-9 12 -27 14 z" fill="#4a2f22" {...line} strokeWidth={2.4} />
        </Face>
      </Card>
    </Drawing>
  );
}

/** A desk with everything one types into, and a piyola of tea. */
export function Desk() {
  return (
    <Drawing name="desk">
      <path d="M44 250 V306 M356 250 V306" {...line} strokeWidth={5} />
      <rect x={24} y={236} width={352} height={15} rx={4} fill={GREEN} {...line} />
      <path d="M186 212 h28 l6 24 h-40 z" fill={MIST} {...line} />
      <rect x={104} y={72} width={192} height={142} rx={11} fill={INK} {...line} />
      <rect x={113} y={81} width={174} height={124} rx={5} fill={PAPER} />
      <path d="M113 86 a5 5 0 0 1 5 -5 h40 v124 h-40 a5 5 0 0 1 -5 -5 z" fill={MIST} />
      <g fill={GREEN}>
        <circle cx={126} cy={99} r={5} />
        <circle cx={126} cy={121} r={5} opacity={0.45} />
        <circle cx={126} cy={143} r={5} opacity={0.45} />
      </g>
      <path d="M136 99 h14 M136 121 h12 M136 143 h15" stroke={GREEN} strokeWidth={3} strokeLinecap="round" opacity={0.6} />
      <g className="lines">
        <rect x={170} y={94} width={66} height={18} rx={9} fill={MIST} />
        <rect x={204} y={119} width={72} height={18} rx={9} fill={CLAY} />
        <rect x={170} y={144} width={50} height={18} rx={9} fill={MIST} />
      </g>
      <rect x={169} y={175} width={108} height={19} rx={9.5} stroke={INK} strokeWidth={2.2} />
      <path className="caret" d="M181 180 v9" stroke={CLAY} strokeWidth={2.6} strokeLinecap="round" />
      <path d="M118 236 l5 -9 h62 l5 9 z" fill={PAPER} {...line} />
      <g>
        <path d="M312 212 h42 q-2 24 -21 24 t-21 -24 z" fill={PAPER} {...line} />
        <path d="M319 221 q5 -6 9 0 t9 0 t9 0" stroke={GREEN} strokeWidth={2.4} strokeLinecap="round" />
        <path className="steam" d="M326 202 q-7 -9 0 -18 t0 -18 M341 204 q-7 -9 0 -18" stroke={INK} strokeWidth={2.4} strokeLinecap="round" opacity={0.45} />
      </g>
      <g>
        <rect x={42} y={222} width={52} height={14} rx={3} fill={CLAY} {...line} />
        <rect x={48} y={208} width={42} height={14} rx={3} fill={PAPER} {...line} />
        <path d="M66 206 q-22 -20 -14 -52 q16 12 16 34 q4 -26 22 -34 q4 34 -18 52" fill={LIFT} {...line} />
      </g>
      <g className="bob">
        <path d="M282 36 h52 a7 7 0 0 1 7 7 v38 a7 7 0 0 1 -7 7 h-52 a7 7 0 0 1 -7 -7 v-38 a7 7 0 0 1 7 -7 z" fill={CLAY} {...line} />
        <path d="M277 41 l31 24 l31 -24" {...line} />
      </g>
    </Drawing>
  );
}

/** A sandiq, the painted chest of a home: what is yours stays yours. With `done` it is shut and ticked. */
export function Chest({ done = false }: { done?: boolean }) {
  const flower = (x: number) => (
    <g transform={`translate(${x} 232)`} stroke={SAND} strokeWidth={3} strokeLinecap="round" strokeLinejoin="round">
      <path d="M0 26 v-20 M0 14 q-13 0 -14 -12 q12 0 14 12 q2 -12 14 -12 q-1 12 -14 12" />
      <path d="M0 4 q-9 -11 0 -23 q9 12 0 23" fill={CLAY} />
    </g>
  );
  return (
    <Drawing name="chest">
      {done ? (
        <g className="shut">
          <path d="M58 158 v-26 q0 -62 62 -62 h160 q62 0 62 62 v26 z" fill={LIFT} {...line} strokeWidth={4} />
          <path d="M108 158 v-86 M292 158 v-86" stroke={INK} strokeWidth={4} />
          <path d="M136 98 h128 M136 118 h128" stroke={SAND} strokeWidth={3} strokeDasharray="2 11" strokeLinecap="round" />
        </g>
      ) : (
        <>
          <path d="M70 156 L58 74 q-6 -44 40 -44 h204 q46 0 40 44 l-12 82 z" fill="#153a2a" {...line} strokeWidth={4} />
          <path d="M84 156 L75 80 q-3 -32 28 -32 h194 q31 0 28 32 l-9 76 z" fill={SAND} {...line} />
          <g className="peek">
            <rect x={212} y={62} width={84} height={112} rx={8} fill={CLAY} transform="rotate(11 254 118)" {...line} />
            <path d="M236 92 l42 8 M233 109 l42 8" stroke={PAPER} strokeWidth={5} strokeLinecap="round" />
            <rect x={106} y={70} width={90} height={104} rx={8} fill={PAPER} transform="rotate(-8 151 122)" {...line} />
            <path d="M121 107 l47 -7 M124 124 l34 -5" stroke={GREEN} strokeWidth={5} strokeLinecap="round" />
          </g>
        </>
      )}
      <path d="M58 158 h284 v104 a16 16 0 0 1 -16 16 h-252 a16 16 0 0 1 -16 -16 z" fill={GREEN} {...line} strokeWidth={4} />
      <rect x={46} y={148} width={308} height={26} rx={8} fill={LIFT} {...line} strokeWidth={4} />
      <path d="M108 174 v104 M292 174 v104" stroke={INK} strokeWidth={4} />
      <path d="M64 161 h26 M310 161 h26 M124 161 h34 M242 161 h34" stroke={SAND} strokeWidth={3} strokeLinecap="round" strokeDasharray="1 8" />
      {flower(83)}
      {flower(317)}
      <path d="M78 278 v13 M322 278 v13" {...line} strokeWidth={9} />
      <g className="lock">
        <circle cx={200} cy={206} r={43} fill={INK} stroke={PAPER} strokeWidth={5} />
        {done ? (
          <path className="draw" pathLength={1} d="M181 207 l13 14 l26 -30" stroke={PAPER} strokeWidth={8} strokeLinecap="round" strokeLinejoin="round" />
        ) : (
          <>
            <path d="M187 202 v-10 a13 13 0 0 1 26 0 v10" stroke={PAPER} strokeWidth={6} />
            <rect x={180} y={201} width={40} height={30} rx={7} fill={PAPER} />
            <path d="M200 212 v8" stroke={INK} strokeWidth={5} strokeLinecap="round" />
          </>
        )}
      </g>
    </Drawing>
  );
}

/** Faster than a horse: a flying carpet with a microphone for a rider. On the dark slide. */
export function Carpet() {
  return (
    <Drawing name="carpet" box="0 0 220 150">
      <g stroke={PAPER} strokeWidth={3} strokeLinecap="round" opacity={0.55} className="trail">
        <path d="M4 84 h26 M14 100 h22 M2 116 h20" />
      </g>
      <g className="fly">
        <path d="M46 92 q34 -26 74 -4 t84 -14 l-16 32 q-40 26 -78 8 t-76 14 z" fill={CLAY} stroke={PAPER} strokeWidth={3} strokeLinejoin="round" />
        <path d="M62 97 q28 -15 58 1 t66 -8 l-6 11 q-34 16 -66 2 t-58 6 z" fill={GREEN} stroke={PAPER} strokeWidth={2} strokeLinejoin="round" />
        <path d="M84 102 l5 -4 l5 4 l-5 4 z M122 105 l5 -4 l5 4 l-5 4 z M156 101 l5 -4 l5 4 l-5 4 z" fill={PAPER} />
        <path d="M34 128 l-8 5 M38 119 l-10 3 M42 109 l-10 0 M206 76 l10 -4 M201 86 l11 -1 M196 97 l10 3" stroke={PAPER} strokeWidth={3} strokeLinecap="round" />
        <g>
          <path d="M126 76 v17 M112 95 h28" stroke={PAPER} strokeWidth={4} strokeLinecap="round" />
          <path d="M107 46 v7 a19 19 0 0 0 38 0 v-7" stroke={PAPER} strokeWidth={4} strokeLinecap="round" />
          <rect x={114} y={18} width={24} height={45} rx={12} fill={PAPER} />
          <path d="M119 32 h9 M119 41 h9" stroke={GREEN} strokeWidth={3} strokeLinecap="round" />
        </g>
      </g>
    </Drawing>
  );
}
