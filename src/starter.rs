//! Pertanyaan dan dashboard pembuka untuk data contoh Kedai Kopi Nusa.
use crate::app::App;
use crate::drivers::ConnSpec;
use crate::query::sql::Dialect;
use crate::query::{Ask, Native};
use crate::store::{Board, Card, Tile};
use crate::types::{Fail, Field, Res, Table};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

pub const FILE: &str = "sample-coffee-shop.db";

/// Siapkan berkas contoh dan sambungannya. Aman dipanggil setiap kali Tilik dibuka.
pub async fn ensure(app: &Arc<App>) -> Res<()> {
    let mut known = app.store.sources()?.into_iter().find(|s| s.kind == "sample");
    if let Some(old) = known.take_if(|s| s.spec.path.as_deref().is_some_and(|p| p.ends_with("contoh-kedai-kopi.db"))) {
        app.forget_engine(old.id);
        if app.store.retire_sample(old.id)?
            && let Some(p) = old.spec.path.map(std::path::PathBuf::from).filter(|p| p.parent() == Some(app.dir.as_path()))
        {
            let _ = std::fs::remove_file(p);
        }
    }
    // Kalau pengguna menghapus data contoh, jangan dibuat lagi.
    if known.is_none() && app.store.setting("sample_done").is_some() {
        return Ok(());
    }
    let path = app.dir.join(FILE);
    let (p, today) = (path.clone(), app.now().date());
    let added = tokio::task::spawn_blocking(move || crate::sample::ensure(&p, today)).await.map_err(|e| Fail::with("The sample data could not be created.", e))??;
    let id = match &known {
        Some(s) => s.id,
        None => app.store.add_source("Nusa Coffee (sample)", Dialect::Sqlite, &ConnSpec { path: Some(path.to_string_lossy().into_owned()), ..Default::default() }, "sample")?,
    };
    if added > 0 || known.as_ref().is_none_or(|s| s.status != "ready") {
        app.sync(id).await?;
    }
    if app.store.setting("sample_done").is_none() {
        describe(app, id)?;
        cards(app, id)?;
        app.store.set_setting("sample_done", "1")?;
    }
    Ok(())
}

struct Look {
    tables: Vec<Arc<Table>>,
}
impl Look {
    fn t(&self, name: &str) -> Res<&Arc<Table>> {
        self.tables.iter().find(|t| t.name == name).ok_or_else(|| Fail::not_found("The sample table"))
    }
    fn f(&self, table: &str, name: &str) -> Res<&Field> {
        self.t(table)?.fields.iter().find(|f| f.name == name).ok_or_else(|| Fail::not_found("The sample column"))
    }
}

fn look(app: &App, id: i64) -> Look {
    Look { tables: app.store.meta().tables.values().filter(|t| t.db_id == id).cloned().collect() }
}

fn describe(app: &App, id: i64) -> Res<()> {
    let l = look(app, id);
    for (t, d) in [
        ("branches", "The coffee shops, their cities, and seating."),
        ("menu", "Items for sale, with price and cost."),
        ("members", "Customers who signed up as members."),
        ("orders", "One row per receipt."),
        ("order_items", "What is on each receipt: which item, and how many."),
    ] {
        app.store.edit_table(l.t(t)?.id, &json!({ "description": d }))?;
    }
    app.store.edit_table(l.t("info")?.id, &json!({ "hidden": true }))?;
    for (t, f) in [("menu", "price"), ("menu", "cost"), ("orders", "subtotal"), ("orders", "discount"), ("orders", "total"), ("order_items", "price"), ("order_items", "subtotal")] {
        app.store.edit_field(l.f(t, f)?.id, &json!({ "semantic": "money" }))?;
    }
    Ok(())
}

fn cards(app: &App, id: i64) -> Res<()> {
    let l = look(app, id);
    let folder = app.store.save_folder(0, "Sample: Nusa Coffee", None)?;
    let (trx, item) = (l.t("orders")?.id, l.t("order_items")?.id);
    let f = |t: &str, n: &str| -> Res<i64> { Ok(l.f(t, n)?.id) };
    let (time, total) = (json!({ "field": f("orders", "ordered_at")? }), json!({ "field": f("orders", "total")? }));
    let branch = json!({ "field": f("branches", "name")?, "via": f("orders", "branch_id")? });
    let menu = json!({ "field": f("menu", "name")?, "via": f("order_items", "menu_id")? });
    let kind = json!({ "field": f("menu", "category")?, "via": f("order_items", "menu_id")? });
    let revenue = json!({ "fn": "sum", "col": total, "name": "Revenue" });
    let sold = json!({ "fn": "sum", "col": { "field": f("order_items", "quantity")? }, "name": "Sold" });
    let count = json!({ "fn": "count", "name": "Orders" });
    let month = json!({ "col": time, "bucket": "month" });
    let past = |n: i64| json!({ "col": time, "op": "rel", "args": [{ "dir": "past", "n": n, "unit": "month" }] });

    let save = |name: &str, about: &str, table: i64, q: Value, viz: Value| -> Res<i64> {
        let mut q = q;
        q["db"] = json!(id);
        q["source"] = json!({ "table": table });
        let ask: Ask = serde_json::from_value(json!({ "query": q }))?;
        // Kolom hasil disimpan supaya pertanyaan ini bisa langsung jadi sumber data.
        let cols = app.prepare(&ask, &Default::default(), None)?.cols.unwrap_or_default();
        app.store.save_card(&Card {
            id: 0,
            name: name.into(),
            description: (!about.is_empty()).then(|| about.into()),
            folder_id: Some(folder),
            ask,
            viz,
            cols,
            created_at: String::new(),
            updated_at: String::new(),
            trashed_at: None,
        })
    };

    let a = save("Revenue last month", "Compared with the month before.", trx, json!({ "aggs": [revenue], "groups": [month], "filters": [past(2)] }), json!({ "type": "trend" }))?;
    let b = save("Orders last month", "Compared with the month before.", trx, json!({ "aggs": [count], "groups": [month], "filters": [past(2)] }), json!({ "type": "trend" }))?;
    let c = save(
        "Average order value",
        "Compared with the month before.",
        trx,
        json!({ "aggs": [{ "fn": "avg", "col": total, "name": "Average order" }], "groups": [month], "filters": [past(2)] }),
        json!({ "type": "trend", "decimals": 0 }),
    )?;
    let d = save("Average rating", "From customers who left a rating, on a scale of 1 to 5.", trx, json!({ "aggs": [{ "fn": "avg", "col": { "field": f("orders", "rating")? }, "name": "Rating" }] }), json!({ "type": "gauge", "min": 1, "max": 5, "decimals": 2 }))?;
    let e = save("Revenue by month", "", trx, json!({ "aggs": [revenue], "groups": [month], "filters": [past(24)] }), json!({ "type": "area" }))?;
    let g = save(
        "Orders by channel",
        "The share of delivery keeps growing.",
        trx,
        json!({ "aggs": [count], "groups": [month, { "col": { "field": f("orders", "channel")? } }], "filters": [past(12)] }),
        json!({ "type": "bar", "stack": "stack" }),
    )?;
    let h = save("Revenue by branch", "", trx, json!({ "aggs": [revenue], "groups": [{ "col": branch }], "sort": [{ "agg": 0, "desc": true }] }), json!({ "type": "row" }))?;
    let to_trx = json!([{ "alias": "Orders", "source": { "table": trx }, "on": [{ "left": { "field": f("order_items", "order_id")? }, "right": { "field": f("orders", "id")? } }] }]);
    let i = save("Top 10 menu items", "By number of items sold.", item, json!({ "joins": to_trx, "aggs": [sold], "groups": [{ "col": menu }], "sort": [{ "agg": 0, "desc": true }], "limit": 10 }), json!({ "type": "row" }))?;
    let j = save("Busiest hours", "", trx, json!({ "aggs": [count], "groups": [{ "col": time, "bucket": "hour_of_day" }] }), json!({ "type": "bar" }))?;
    let k = save("Payment methods", "", trx, json!({ "aggs": [count], "groups": [{ "col": { "field": f("orders", "payment")? } }], "sort": [{ "agg": 0, "desc": true }] }), json!({ "type": "share" }))?;
    save(
        "Items sold by category and branch",
        "",
        item,
        json!({
            "joins": to_trx,
            "aggs": [sold],
            "groups": [{ "col": { "field": f("branches", "name")?, "via": f("orders", "branch_id")?, "join": "Orders" } }, { "col": kind }],
        }),
        json!({ "type": "pivot" }),
    )?;
    save(
        "Margin by menu item",
        "A formula column example: (price - cost) divided by price.",
        l.t("menu")?.id,
        json!({ "custom": [{ "name": "Margin", "expr": "([Price] - [Cost]) / [Price]" }], "sort": [{ "col": { "custom": "Margin" }, "desc": true }] }),
        json!({ "type": "table", "formats": { "Margin": { "style": "percent", "decimals": 1 } } }),
    )?;
    let sql = "-- An SQL example with variables. The part inside [[ ]] is only used when it is filled in.\nSELECT m.name AS item, m.category, SUM(i.quantity) AS sold, SUM(i.subtotal) AS revenue\nFROM order_items i\nJOIN orders o ON o.id = i.order_id\nJOIN menu m ON m.id = i.menu_id\nWHERE 1 = 1\n  [[AND m.category = {{category}}]]\n  [[AND {{time}}]]\nGROUP BY m.name, m.category\nORDER BY revenue DESC";
    let vars: BTreeMap<String, crate::query::Var> = serde_json::from_value(json!({
        "category": { "type": "text", "label": "Category" },
        "time": { "type": "field", "label": "Time", "field": f("orders", "ordered_at")?, "alias": "o" },
    }))?;
    app.store.save_card(&Card {
        id: 0,
        name: "Menu items and revenue (SQL)".into(),
        description: Some("Written in SQL, with variables.".into()),
        folder_id: Some(folder),
        ask: Ask::Native(Native { db: id, sql: sql.into(), vars }),
        viz: json!({ "type": "table" }),
        cols: vec![],
        created_at: String::new(),
        updated_at: String::new(),
        trashed_at: None,
    })?;

    let on = |city: Value, time: Value| json!({ "maps": { "time": { "col": time }, "city": { "col": city } } });
    let city = json!({ "field": f("branches", "city")?, "via": f("orders", "branch_id")? });
    let here = || on(city.clone(), time.clone());
    let only_city = || json!({ "maps": { "city": { "col": city } } });
    let tile = |card: i64, x: i64, y: i64, w: i64, h: i64, opts: Value| Tile { id: 0, card_id: Some(card), kind: "card".into(), x, y, w, h, opts };
    // Item tidak punya jalur langsung ke cabang, jadi saringannya lewat transaksi yang digabungkan.
    let joined = json!({ "maps": {
        "time": { "col": { "field": f("orders", "ordered_at")?, "join": "Orders" } },
        "city": { "col": { "field": f("branches", "city")?, "via": f("orders", "branch_id")?, "join": "Orders" } },
    } });
    let tiles = vec![
        tile(a, 0, 0, 6, 4, only_city()),
        tile(b, 6, 0, 6, 4, only_city()),
        tile(c, 12, 0, 6, 4, only_city()),
        tile(d, 18, 0, 6, 4, here()),
        tile(e, 0, 4, 14, 8, here()),
        tile(h, 14, 4, 10, 8, here()),
        tile(g, 0, 12, 12, 8, here()),
        tile(j, 12, 12, 12, 8, here()),
        tile(i, 0, 20, 14, 9, joined),
        tile(k, 14, 20, 10, 9, here()),
    ];
    let board = app.store.save_board(&Board {
        id: 0,
        name: "Coffee shop overview".into(),
        description: Some("A sample dashboard. All numbers are made up, so feel free to play with it.".into()),
        folder_id: Some(folder),
        params: json!([
            { "id": "time", "name": "Time", "type": "date" },
            { "id": "city", "name": "City", "type": "text", "field": f("branches", "city")? },
        ]),
        tiles,
        created_at: String::new(),
        updated_at: String::new(),
        trashed_at: None,
    })?;
    app.store.star("board", board, true)
}
