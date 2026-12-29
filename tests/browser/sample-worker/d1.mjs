// A stand-in for a Cloudflare D1 binding, built on Node's own SQLite
// (`node:sqlite`), so the sample route runs on this machine with no
// package. It offers only the calls sync.mjs makes: `prepare(sql)`,
// `bind(...values)`, `first()`, `all()`, `run()` and `batch(statements)`,
// which runs its statements in one transaction. It says nothing about how
// a real D1 database behaves beyond those calls.
import { DatabaseSync } from "node:sqlite";

const plain = (row) => (row ? { ...row } : null);

class Statement {
  constructor(db, sql, values = []) {
    this.db = db;
    this.sql = sql;
    this.values = values;
  }

  bind(...values) {
    // D1 refuses undefined; so does the stand-in, so a bug shows here.
    for (const v of values) {
      if (v === undefined) throw new TypeError(`D1_TYPE_ERROR: undefined bound in ${this.sql}`);
    }
    return new Statement(this.db, this.sql, values);
  }

  _run() {
    const s = this.db.prepare(this.sql);
    const r = s.run(...this.values);
    return { success: true, results: [], meta: { changes: Number(r.changes), last_row_id: Number(r.lastInsertRowid) } };
  }

  async first(column) {
    const row = plain(this.db.prepare(this.sql).get(...this.values));
    if (column !== undefined) return row ? row[column] : null;
    return row;
  }

  async all() {
    const results = this.db.prepare(this.sql).all(...this.values).map(plain);
    return { success: true, results, meta: {} };
  }

  async run() {
    return this._run();
  }
}

export class FakeD1 {
  constructor() {
    this.db = new DatabaseSync(":memory:");
  }

  prepare(sql) {
    return new Statement(this.db, sql);
  }

  async batch(statements) {
    this.db.exec("BEGIN");
    try {
      const out = statements.map((s) => s._run());
      this.db.exec("COMMIT");
      return out;
    } catch (e) {
      this.db.exec("ROLLBACK");
      throw e;
    }
  }

  /** Every row of a query, for the runner's own reads. */
  rows(sql, ...values) {
    return this.db.prepare(sql).all(...values).map(plain);
  }

  close() {
    this.db.close();
  }
}
