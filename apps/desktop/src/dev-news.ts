import type { NewsCard } from "./api";
import type { Locale } from "./i18n";

// Made-up news for `dev-ipc.ts`, with words as long as real ones get.

const WORDS = {
  uz: {
    over: "Yangilik",
    title: "Matn endi *özi tartibga* tuşadi",
    body: "Bir narsani aytib, keyin fikringizdan qaytsangiz, Yozma faqat oxirgi gapingizni qoldiradi.\n\nSozlamalarda heç narsani özgartiriş şart emas: keyingi diktantdan boşlab işlaydi.",
    buttons: ["Sinab köriş", "Keyinroq"],
    question: "Yozmani köproq *nima uçun* işlatasiz?",
    ask: "Bitta javob yetarli. U keyingi yangilikni tanlaşimizga yordam beradi.",
    options: ["Telegram va WhatsApp xabarlari", "Iş hujjatlari va xatlar", "AI bilan suhbat", "Eslatma va rejalar", "Dars va öqiş", "Boşqa narsa"],
    long: "Biz har bir javobni öqiymiz. ",
  },
  ru: {
    over: "Новое",
    title: "Текст теперь *сам приводит себя* в порядок",
    body: "Если вы что-то сказали, а потом передумали, Yozma оставит только последний вариант фразы.\n\nВ настройках ничего менять не нужно: это работает со следующей диктовки.",
    buttons: ["Попробовать сейчас", "Напомнить позже"],
    question: "Для чего вы *чаще всего* пользуетесь Yozma?",
    ask: "Достаточно одного ответа. Он поможет нам выбрать, что делать дальше.",
    options: ["Сообщения в Telegram и WhatsApp", "Рабочие документы и деловая переписка", "Разговоры с искусственным интеллектом", "Заметки, планы и напоминания", "Учёба и подготовка к занятиям", "Для чего-то другого"],
    long: "Мы читаем каждый ответ и действительно меняем Yozma, опираясь на них. ",
  },
};

export function devNews(query: URLSearchParams, locale: Locale): NewsCard {
  const words = locale === "ru" ? WORDS.ru : WORDS.uz;
  const kind = query.get("kind") === "question" ? "question" : "news";
  const asked = kind === "question";
  const buttons = Number(query.get("buttons") ?? (asked ? 0 : 2));
  return {
    id: "dev-1",
    kind,
    look: (query.get("look") as NewsCard["look"] | null) ?? "green",
    over: query.has("noover") ? null : words.over,
    title: asked ? words.question : words.title,
    body: (asked ? words.ask : words.body) + (query.has("long") ? `\n\n${words.long.repeat(6).trim()}\n\n${words.long.repeat(3).trim()}` : ""),
    picture: query.has("picture"),
    buttons: words.buttons.slice(asked ? 1 : 0, (asked ? 1 : 0) + buttons).map((label, index) => ({ id: `b${index}`, label, action: index === 0 && !asked ? "page" : "close", target: index === 0 && !asked ? "transforms" : null })),
    options: asked ? words.options.slice(0, Number(query.get("options") ?? 3)).map((label, index) => ({ id: String(index + 1), label })) : [],
    write: query.has("write"),
  };
}
