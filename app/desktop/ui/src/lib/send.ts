// 送信の組み立て（v0.6.3）。宛先の二重付与を防ぐ。
//
// - 本文の先頭が `@Bot名 ` なら、**その `@` の宛先を優先**し、本文からは `@Bot名` を除く。
// - そうでなければ、選んである送信先（既定 / 一覧）をそのまま使う。
// - `pair` / `status` / `update` は `@` を除いた本文で判定する（`@bob status` は status）。
// - 送信行に出す宛先（`effectiveTarget`）と実際に送る宛先は必ず同じ値になる。

import { mentionTarget } from "./mention"

const ACTION_PATTERN = /^(pair|status|update)(\s|$)/;
// `@Bot名 文` は入力自体が送信先を持つ（Rust 側の launcher が解釈する）。
const MENTION_PATTERN = /^@[^\s]+(\s|$)/;

export type SendDecision =
  | { ok: true }
  | { ok: false; reason: "no-target" };

export type SendCommand = "pair" | "status" | "update";

export type SendPlan = {
  /** 実際に送る宛先（表示と同じ値）。 */
  target: string | null;
  /** 宛先として消費したあとの本文（`@Bot名` は含まない）。 */
  body: string;
  /** バックエンドに渡す 1 行。コマンドなら本文そのもの。 */
  input: string;
  /** コマンドとして扱うならその名前。 */
  command: SendCommand | null;
};

export function decideSend(target: string | null, text: string): SendDecision {
  if (target !== null) return { ok: true }
  const trimmed = text.trim()
  // status / pair / update は送信先が要らない操作。
  if (ACTION_PATTERN.test(trimmed)) return { ok: true }
  // `@Bot名 文` は送信先を本文に書いている（Tab 補完の確定もこの形）。
  if (MENTION_PATTERN.test(trimmed)) return { ok: true }
  return { ok: false, reason: "no-target" }
}

/**
 * 実際に送る 1 行を組み立てる。
 *
 * 既定の送信先があるときに `@bob hello` を打つと、以前は `@alice @bob hello` の
 * ように二重に付いていた（ホストは alice を宛先に取り、本文に `@bob` が残った）。
 * 本文が `@Bot名 ` で始まるときは、そちらを宛先にして本文からは取り除く。
 */
export function planSend(target: string | null, text: string): SendPlan {
  // 先頭の空白だけ落とす（末尾の空白は本文の一部なので触らない）。
  const head = text.replace(/^\s+/, "")
  const mentioned = mentionTarget(head)
  const body =
    mentioned === null ? text : head.slice(mentioned.length + 1).replace(/^\s+/, "")
  const effective = mentioned ?? target
  const command = ACTION_PATTERN.exec(body.trim())
  return {
    target: effective,
    body,
    // コマンドは宛先を付けない（バックエンドが操作として解釈する）。
    input: command !== null ? body.trim() : effective === null ? body : `@${effective} ${body}`,
    command: command !== null ? (command[1] as SendCommand) : null,
  }
}
