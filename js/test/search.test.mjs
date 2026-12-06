import test from "node:test";
import assert from "node:assert/strict";

import { tokenize, buildQueryWeights, search } from "../src/search.mjs";

const top = (q, n = 1) => search(q, { limit: n }).results.map((r) => r.id);

test("tokenize keeps Korean words and adds bigrams", () => {
  const t = tokenize("코드베이스 구조");
  assert.ok(t.includes("코드베이스"));
  assert.ok(t.includes("코드"));
  assert.ok(t.includes("구조"));
});

test("tokenize strips Korean particles and splits script boundaries", () => {
  assert.ok(tokenize("PPT를").includes("ppt"));
  assert.ok(tokenize("TDD로").includes("tdd"));
  assert.ok(tokenize("테스트가").includes("테스트"));
});

test("tokenize normalizes English plurals", () => {
  const t = tokenize("vulnerabilities reviews");
  assert.ok(t.includes("vulnerability"));
  assert.ok(t.includes("review"));
});

test("direct query terms outweigh synonym expansions", () => {
  const w = buildQueryWeights("결제 실패");
  assert.equal(w.get("결제"), 1.0);
  assert.equal(w.get("payment"), 0.55);
  assert.ok(w.get("payment") < w.get("결제"));
});

test("debugging query picks the debugging skill", () => {
  assert.equal(top("결제 실패 버그 원인 찾기")[0], "diagnosing-bugs");
});

test("a bare bug mention outweighs the domain word", () => {
  assert.equal(top("결제 실패 버그")[0], "diagnosing-bugs");
});

test("code review query picks code-review, not pr", () => {
  assert.equal(top("PR 코드 리뷰해줘")[0], "code-review");
});

test("spreadsheet query picks xlsx", () => {
  assert.equal(top("엑셀 파일에서 표 추출해서 정리")[0], "xlsx");
});

test("word document query picks docx", () => {
  assert.equal(top("워드 문서 작성해줘")[0], "docx");
});

test("obsidian query picks an obsidian skill", () => {
  assert.match(top("옵시디언 노트에서 검색")[0], /^obsidian-/);
});

test("copywriting query picks copywriting", () => {
  assert.equal(top("뉴스레터 카피 써줘")[0], "copywriting");
});

test("nonsense query has no match", () => {
  assert.equal(search("zxqv wplk").results.length, 0);
});

test("results are sorted by descending score", () => {
  const scores = search("landing page redesign", { limit: 5 }).results.map((r) => r.score);
  for (let i = 1; i < scores.length; i++) assert.ok(scores[i - 1] >= scores[i]);
});
