// DataForSEO's Maps SERP and business profile, answering what the conductor asks of a configured account: three places about the coordinate asked from, each a USD cost.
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
});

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
    res.statusCode = 404;
    res.end(JSON.stringify({ status_code: 40400, status_message: "Not Found." }));
  });
}).listen(Number(port), "127.0.0.1");
