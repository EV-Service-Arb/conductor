// DataForSEO's Maps SERP, business profile, Google Ads keyword data and AI engines' answers, answering what the conductor asks of a configured account: three places about the coordinate asked from, the answers naming and citing them and a fourth in an order that moves with the point, each a USD cost.
import { createServer } from "node:http";

import { readFileSync } from "node:fs";

const [port, state] = process.argv.slice(2);
if (!port || !state) throw new Error("usage: dataforseo-fake.mjs <port> <the stack's state dir>");

// outlives a run like the stack does, and goes with it: once it has seen the stack's pid alive, its absence ends it
let seen = false;
setInterval(() => {
  try {
    process.kill(Number(readFileSync(`${state}/pid`, "utf8")), 0);
    seen = true;
  } catch {
    if (seen) process.exit(0);
  }
}, 10_000);

const answer = (body) => ({ status_code: 20000, status_message: "Ok.", cost: 0.002, tasks: [{ status_code: 20000, ...body }] });

const place = (i, lat, lng) => ({
  type: "maps_search",
  rank_group: i + 1,
  place_id: `fake-plumber-${i}`,
  title: `Fake plumber ${i + 1}`,
  latitude: lat + 0.0004 * i,
  longitude: lng + 0.0004 * i,
  rating: { value: 4.5 - i / 10, votes_count: 20 + i },
  category: "Plumber",
  category_ids: ["plumber"],
  url: `https://fake-plumber-${i + 1}.example/`,
});

const AI = ["/v3/ai_optimization/chat_gpt/llm_scraper/live/advanced", "/v3/ai_optimization/gemini/llm_scraper/live/advanced", "/v3/ai_optimization/perplexity/llm_responses/live", "/v3/serp/google/ai_mode/live/advanced", "/v3/serp/google/organic/live/advanced"];

// two of four fake plumbers (the fourth in no Maps pack) and a business none tracks, in an order turning with the point; the first's site cited
const said = (lat, lng) => {
  const k = Math.abs(Math.round(lat * 1000) + Math.round(lng * 1000)) % 4;
  const [a, b] = [k, (k + 1) % 4];
  return {
    markdown: `1. **Fake plumber ${a + 1}**, quick to answer. 2. Fake plumber ${b + 1}. 3. Plomberie du Centre.`,
    cited: [`https://fake-plumber-${a + 1}.example/contact`, "https://www.pagesjaunes.fr/plombiers"],
  };
};

createServer((req, res) => {
  let raw = "";
  req.on("data", (c) => (raw += c));
  req.on("end", () => {
    res.setHeader("content-type", "application/json");
    if (req.url === "/") return res.end("{}"); // stack.ts asks whether it is up
    const [ask] = JSON.parse(raw || "[{}]");
    const [lat, lng] = String(ask.location_coordinate ?? "0,0").split(",").map(Number);
    if (req.url === "/v3/serp/google/maps/live/advanced") {
      const items = [0, 1, 2].map((i) => place(i, lat, lng));
      return res.end(JSON.stringify(answer({ result: [{ items_count: items.length, items }] })));
    }
    if (req.url === "/v3/business_data/google/my_business_info/live") {
      return res.end(JSON.stringify(answer({ result: [{ items: [{ ...place(0, lat, lng), place_id: String(ask.keyword).replace(/^place_id:/, "") }] }] })));
    }
    if (req.url === "/v3/keywords_data/google_ads/search_volume/live") {
      return res.end(JSON.stringify(answer({ result: ask.keywords.map((keyword, i) => ({ keyword, search_volume: i === 1 ? null : Math.round(9900 / (i + 1)), competition_index: 40 + i })) })));
    }
    if (AI.includes(req.url)) {
      const { markdown, cited } = said(lat, lng);
      const cost = { ...answer({}), cost: 0.004 };
      const result =
        req.url.includes("chat_gpt") || req.url.includes("gemini")
          ? { markdown, sources: cited.map((url) => ({ url, domain: new URL(url).host })), brand_entities: [{ title: "Plomberie du Centre", urls: [] }], items: [] }
          : req.url.includes("perplexity")
            ? { model_name: "sonar", items: [{ type: "message", sections: [{ type: "text", text: markdown, annotations: cited.map((url) => ({ title: url, url })) }] }], search_results: [] }
            : { items: [{ type: "ai_overview", markdown, references: cited.map((url) => ({ source: "web", domain: new URL(url).host, url, title: url, text: "" })) }] };
      return res.end(JSON.stringify({ ...cost, tasks: [{ status_code: 20000, result: [result] }] }));
    }
    if (req.url === "/v3/keywords_data/google_ads/keywords_for_keywords/live") {
      const seed = ask.keywords[0];
      const ideas = ["urgence", "pas cher", "24h", "fuite", "chauffe eau"].map((w, i) => ({ keyword: `${seed} ${w}`, search_volume: 2400 - 400 * i, competition_index: 30 + 10 * i }));
      return res.end(JSON.stringify(answer({ result: ideas })));
    }
    res.statusCode = 404;
    res.end(JSON.stringify({ status_code: 40400, status_message: "Not Found." }));
  });
}).listen(Number(port), "127.0.0.1");
