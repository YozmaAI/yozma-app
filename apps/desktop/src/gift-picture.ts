/** What the picture of the card says. All of it is already in the person's language. */
export interface GiftWords {
  number: string;
  caption: string;
  name: string | null;
  /** On a chip of its own, unless the plan is the big word already. */
  plan: string | null;
  badge: string | null;
}

const [WIDTH, HEIGHT] = [1080, 1350];
const CARD = { x: 190, y: 150, width: 700, height: 950, round: 58 };
const PAPER = "#fdfbf7";
const CLAY = "#d96b43";

/** The fine lines of the card, as on money: one ellipse turned many times. */
export const ROSETTE = Array.from({ length: 24 }, (_, index) => index * 7.5);

/** Breaks a long name into lines, the last with an ellipsis if there is no room. */
export function nameLines(name: string, most: number, fits: (text: string) => boolean): string[] {
  const lines: string[] = [];
  let words = name.trim().split(/\s+/);
  while (words.length > 0 && lines.length < most) {
    let count = words.length;
    while (count > 1 && !fits(words.slice(0, count).join(" "))) count--;
    lines.push(words.slice(0, count).join(" "));
    words = words.slice(count);
  }
  if (words.length > 0) {
    let last = `${lines[lines.length - 1]}…`;
    while (last.length > 2 && !fits(last)) last = `${last.slice(0, -2).trimEnd()}…`;
    lines[lines.length - 1] = last;
  }
  return lines;
}

function loaded(source: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const image = new Image();
    image.onload = () => resolve(image);
    image.onerror = () => reject(new Error(`no ${source}`));
    image.src = source;
  });
}

/** The card as a picture to send to friends, tall enough for a story. */
export async function giftPicture(words: GiftWords): Promise<Blob> {
  const canvas = document.createElement("canvas");
  [canvas.width, canvas.height] = [WIDTH, HEIGHT];
  const pen = canvas.getContext("2d");
  if (!pen) throw new Error("no canvas");
  // The same typefaces as on the page: which one draws a letter depends on the alphabet and the system.
  const page = getComputedStyle(document.documentElement);
  const [plain, display] = [getComputedStyle(document.body).fontFamily, page.getPropertyValue("--font-display") || "serif"];
  const all = Object.values(words).join("") + "Yozma.app";
  const [logo] = await Promise.all([loaded("/art/logo.png"), document.fonts.load(`600 150px ${display}`, words.number), document.fonts.load(`600 40px ${plain}`, all), document.fonts.load(`500 40px ${plain}`, all)]);
  const { x, y, width, height, round } = CARD;
  const middle = x + width / 2;

  const floor = pen.createLinearGradient(0, 0, WIDTH, HEIGHT);
  floor.addColorStop(0, "#dfe6dd");
  floor.addColorStop(0.5, "#f5f2ea");
  floor.addColorStop(1, "#efd2bf");
  pen.fillStyle = floor;
  pen.fillRect(0, 0, WIDTH, HEIGHT);

  pen.save();
  pen.shadowColor = "rgb(17 17 17 / 0.34)";
  pen.shadowBlur = 90;
  pen.shadowOffsetY = 46;
  pen.beginPath();
  pen.roundRect(x, y, width, height, round);
  pen.fillStyle = "#153a2a";
  pen.fill();
  pen.restore();

  pen.save();
  pen.beginPath();
  pen.roundRect(x, y, width, height, round);
  pen.clip();
  const depth = pen.createLinearGradient(x, y, x + width, y + height);
  depth.addColorStop(0, "#12331f");
  depth.addColorStop(0.55, "#1e4d38");
  depth.addColorStop(1, "#2d6a52");
  pen.fillStyle = depth;
  pen.fillRect(x, y, width, height);
  const glow = pen.createRadialGradient(x + width, y + height, 0, x + width, y + height, 620);
  glow.addColorStop(0, "rgb(217 107 67 / 0.75)");
  glow.addColorStop(1, "rgb(217 107 67 / 0)");
  pen.fillStyle = glow;
  pen.fillRect(x, y, width, height);
  pen.strokeStyle = "rgb(253 251 247 / 0.1)";
  pen.lineWidth = 2;
  for (const turn of ROSETTE) {
    pen.beginPath();
    pen.ellipse(middle, y + height * 0.47, 400, 172, (turn * Math.PI) / 180, 0, Math.PI * 2);
    pen.stroke();
  }
  pen.restore();

  pen.textBaseline = "alphabetic";
  pen.fillStyle = PAPER;
  pen.save();
  pen.beginPath();
  pen.roundRect(x + 52, y + 52, 72, 72, 18);
  pen.clip();
  pen.drawImage(logo, x + 52, y + 52, 72, 72);
  pen.restore();
  pen.font = `600 42px ${plain}`;
  pen.fillText("Yozma", x + 144, y + 103);
  if (words.badge) {
    pen.font = `600 25px ${plain}`;
    const wide = pen.measureText(words.badge).width + 48;
    pen.beginPath();
    pen.roundRect(x + width - 52 - wide, y + 63, wide, 50, 25);
    pen.strokeStyle = "rgb(253 251 247 / 0.5)";
    pen.stroke();
    pen.fillText(words.badge, x + width - 28 - wide, y + 97);
  }

  pen.textAlign = "center";
  let size = 176;
  do {
    size -= 8;
    pen.font = `600 ${size}px ${display}`;
  } while (size > 40 && pen.measureText(words.number).width > width - 110);
  pen.fillText(words.number, middle, y + height * 0.51);
  pen.font = `500 38px ${plain}`;
  pen.fillStyle = "rgb(253 251 247 / 0.86)";
  pen.fillText(words.caption, middle, y + height * 0.51 + 66);

  pen.textAlign = "left";
  if (words.plan) {
    pen.font = `600 30px ${plain}`;
    pen.beginPath();
    pen.roundRect(x + 52, y + height - 116, pen.measureText(words.plan).width + 52, 62, 31);
    pen.fillStyle = CLAY;
    pen.fill();
    pen.fillStyle = "#111";
    pen.fillText(words.plan, x + 78, y + height - 74);
  }
  if (words.name) {
    pen.font = `600 36px ${plain}`;
    pen.fillStyle = PAPER;
    const lines = nameLines(words.name, 2, (text) => pen.measureText(text).width <= width - 104);
    lines.forEach((text, index) => pen.fillText(text, x + 52, y + height - 150 - (lines.length - 1 - index) * 46));
  }

  pen.textAlign = "center";
  pen.fillStyle = "#1e4d38";
  pen.font = `600 40px ${plain}`;
  pen.fillText("yozma.app", WIDTH / 2, HEIGHT - 96);
  return new Promise((resolve, reject) => canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error("no picture"))), "image/png"));
}
