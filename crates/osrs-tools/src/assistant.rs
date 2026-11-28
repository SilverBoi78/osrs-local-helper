//! The tools a local model can call, the system prompt, and slash commands.
//!
//! Each tool returns compact JSON with plain field names, so a small model
//! can read it, and only numbers the engine worked out. The same tools back
//! the slash commands (`/money`, `/price`, `/player`), which skip the model
//! entirely.

use osrs_data::DataError;
use osrs_engine::GeTax;
use osrs_engine::money::{self, Check, Checked, Evaluation, Filter, Intensity, Source, Status};
use osrs_llm::{ToolOutput, ToolSpec, Toolbox};
use osrs_store::{Hub, Refresh, StoreError, describe_age, now};
use serde_json::{Map, Value, json};

use crate::format::gp;
use crate::money as money_feature;

/// Tools bound to one player's account.
pub struct Assistant<'a> {
    hub: &'a Hub,
    /// Saved gear (slot -> item name) and combat assumptions.
    gear: std::collections::BTreeMap<String, String>,
    combat: osrs_store::config::CombatConfig,
    /// Levels entered for skills the hiscores don't rank.
    entered_levels: std::collections::BTreeMap<String, u32>,
    /// The player's own name, from settings.
    player: Option<String>,
    members: bool,
    /// Also consider the wiki guides imported on this computer.
    include_wiki: bool,
}

impl<'a> Assistant<'a> {
    pub fn new(hub: &'a Hub, player: Option<String>, members: bool) -> Self {
        Self {
            hub,
            gear: Default::default(),
            combat: Default::default(),
            entered_levels: Default::default(),
            player: player.filter(|p| !p.trim().is_empty()),
            members,
            include_wiki: true,
        }
    }

    /// Add the player's saved gear, for the DPS tools.
    pub fn with_gear(
        mut self,
        gear: std::collections::BTreeMap<String, String>,
        combat: osrs_store::config::CombatConfig,
    ) -> Self {
        self.gear = gear;
        self.combat = combat;
        self
    }

    /// Levels the player entered for skills the hiscores don't rank.
    pub fn with_levels(mut self, levels: std::collections::BTreeMap<String, u32>) -> Self {
        self.entered_levels = levels;
        self
    }

    fn own_name(&self) -> Result<&str, String> {
        self.player.as_deref().ok_or_else(|| {
            "No player is set. Ask the user for their RuneScape name; they can set it in Settings."
                .to_string()
        })
    }
}

fn store_message(err: &StoreError, name: &str) -> String {
    match err {
        StoreError::Data(DataError::PlayerNotFound(_)) => {
            format!("No player called \"{name}\" is on the hiscores.")
        }
        StoreError::Data(DataError::InvalidName(_)) => {
            format!("\"{name}\" isn't a valid RuneScape name.")
        }
        other => format!("Couldn't get the data: {other}"),
    }
}

impl Toolbox for Assistant<'_> {
    fn specs(&self) -> Vec<ToolSpec> {
        specs()
    }

    async fn call(&self, name: &str, args: Value) -> Result<ToolOutput, String> {
        match name {
            "get_player" => self.get_player(&args).await,
            "money_methods" => self.money_methods(&args).await,
            "price_lookup" => self.price_lookup(&args).await,
            "item_info" => self.item_info(&args).await,
            "check_requirements" => self.check_requirements(&args).await,
            "wiki_search" => self.wiki_search(&args).await,
            "training_methods" => self.training_methods(&args).await,
            "training_plan" => self.training_plan(&args).await,
            "dps" => self.dps(&args).await,
            "gear_upgrades" => self.gear_upgrades(&args).await,
            "boss_readiness" => self.boss_readiness(&args).await,
            "progress" => self.progress(&args).await,
            "remember" => self.remember(&args).await,
            other => Err(format!("unknown tool {other}")),
        }
    }
}

/// The tool definitions. Descriptions are short and concrete: small models
/// pick tools by them.
pub fn specs() -> Vec<ToolSpec> {
    vec![
        ToolSpec::new(
            "get_player",
            "Look up a player on the official hiscores: skill levels, combat level, total level, quest \
             progress and boss kill counts. Leave name empty for the user's own account, or pass any \
             other player's RuneScape name.",
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Another player's RuneScape name, e.g. \"Lynx Titan\". Omit for the user."}
                }
            }),
        ),
        ToolSpec::new(
            "money_methods",
            "List the best money-making methods (bossing, skilling guides) the user can do right now, with \
             GP per hour at live Grand Exchange prices, plus methods they are close to unlocking. For making \
             money in one named skill (crafting, fletching, smithing...), use training_methods instead.",
            json!({
                "type": "object",
                "properties": {
                    "afk": {"type": "boolean", "description": "Only low-effort, AFK-friendly methods."},
                    "f2p": {"type": "boolean", "description": "Only free-to-play methods."},
                    "min_gp_per_hour": {"type": "integer", "minimum": 0, "description": "Only methods earning at least this much GP per hour."},
                    "category": {"type": "string", "enum": ["Combat", "Skilling", "Processing", "Collecting"]},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 10, "description": "How many to return (default 5)."}
                }
            }),
        ),
        ToolSpec::new(
            "price_lookup",
            "Get the live Grand Exchange price of an item: instant buy and sell price, flip margin after \
             tax, hourly trade volume and buy limit.",
            json!({
                "type": "object",
                "properties": {
                    "item": {"type": "string", "description": "Item name, e.g. \"abyssal whip\" or \"nature rune\"."}
                },
                "required": ["item"]
            }),
        ),
        ToolSpec::new(
            "item_info",
            "Get facts about an item: examine text, members only or not, high and low alchemy values, \
             high alchemy profit, GE buy limit and wiki link.",
            json!({
                "type": "object",
                "properties": {
                    "item": {"type": "string", "description": "Item name."}
                },
                "required": ["item"]
            }),
        ),
        ToolSpec::new(
            "check_requirements",
            "Explain one money-making method for this user, such as tanning red dragonhide, Barrows, \
             Vorkath or crafting blood runes: how it works, the profit each time and per hour at live \
             prices, the cash needed to start, and which skill, quest and diary requirements they meet or \
             miss. Use it for \"how does X work\", \"is X worth it\" and \"can I do X\".",
            json!({
                "type": "object",
                "properties": {
                    "method": {"type": "string", "description": "The activity, e.g. \"Vorkath\", \"Barrows\" or \"blood runes\"."}
                },
                "required": ["method"]
            }),
        ),
        ToolSpec::new(
            "training_methods",
            "Find ways to train a skill without losing money (or while making money): every item the \
             user can make at their levels, priced at live GE prices, with profit, GP per XP, XP per hour \
             and GP per hour. Use it for questions like \"make money while training fletching\" or \
             \"cheapest way to train crafting\". Call it again with a different goal or allowed loss to compare.",
            json!({
                "type": "object",
                "properties": {
                    "skill": {"type": "string", "description": "The skill to train, e.g. \"Fletching\". Always set it when the user names a skill; omit only to look across every skill."},
                    "goal": {"type": "string", "enum": ["profit", "xp"], "description": "profit: most GP per hour (default). xp: most XP per hour within the allowed loss."},
                    "max_loss_per_xp": {"type": "number", "minimum": 0, "description": "GP the user accepts losing per XP. 0 (default) means only break-even or profitable; 2 to 5 is a small loss, 10 or more is buying XP."},
                    "f2p": {"type": "boolean", "description": "Only free-to-play recipes."},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 10, "description": "How many to return (default 6)."}
                }
            }),
        ),
        ToolSpec::new(
            "training_plan",
            "Plan training one skill from the user's current level to a target level: the XP needed, three \
             plans (fastest, cheapest, most AFK) with hours, GP cost or profit and which method to use at which \
             levels, and better methods unlocking within a few levels. Use it for \"how do I get 99 woodcutting\", \
             \"how much XP to 80 fishing\" or \"anything better unlocking soon\".",
            json!({
                "type": "object",
                "properties": {
                    "skill": {"type": "string", "description": "The skill, e.g. \"Woodcutting\"."},
                    "target_level": {"type": "integer", "minimum": 2, "maximum": 99, "description": "The level to reach."}
                },
                "required": ["skill", "target_level"]
            }),
        ),
        ToolSpec::new(
            "dps",
            "The user's damage per second, max hit and accuracy against a monster with the gear they saved, \
             for each attack style. Pass with_items to compare swapping items in (\"what if I used a \
             dragon hunter lance\").",
            json!({
                "type": "object",
                "properties": {
                    "monster": {"type": "string", "description": "Monster name, e.g. \"Vorkath\"."},
                    "on_slayer_task": {"type": "boolean"},
                    "with_items": {"type": "array", "items": {"type": "string"}, "description": "Items to try instead of what's worn in their slot."}
                },
                "required": ["monster"]
            }),
        ),
        ToolSpec::new(
            "gear_upgrades",
            "The best gear setup for the user against a monster within a budget, for one combat style \
             (melee, ranged or magic): what to buy for each slot, what it replaces, its price and the DPS \
             it adds. Starts from the gear they wear. Use it for \"best setup for 20m for Vorkath\" or \
             \"what magic gear should I buy for Zulrah\".",
            json!({
                "type": "object",
                "properties": {
                    "monster": {"type": "string"},
                    "budget": {"type": "integer", "minimum": 0, "description": "Most GP to spend, e.g. 20000000."},
                    "style": {"type": "string", "enum": ["melee", "ranged", "magic"], "description": "Only if the user names a style; otherwise omit it (their weapon's style is used). Don't ask."},
                    "on_slayer_task": {"type": "boolean"}
                },
                "required": ["monster", "budget"]
            }),
        ),
        ToolSpec::new(
            "boss_readiness",
            "Is the user ready for a boss? Requirements met or missing, recommended levels they're short of, \
             their kill count, and how fast they'd kill it with their saved gear. Use it for \"am I ready \
             for Vorkath\" or \"what do I need for Zulrah\".",
            json!({
                "type": "object",
                "properties": {
                    "boss": {"type": "string", "description": "Boss name, e.g. \"Vorkath\", \"General Graardor\", \"Wintertodt\"."},
                    "style": {"type": "string", "enum": ["melee", "ranged", "magic"], "description": "Only if the user names a style."}
                },
                "required": ["boss"]
            }),
        ),
        ToolSpec::new(
            "progress",
            "The user's goals with their progress, and the XP they've gained recently (from saved hiscores \
             snapshots). Use it for \"how am I doing on my goals\" or \"what did I gain this week\".",
            json!({
                "type": "object",
                "properties": {
                    "days": {"type": "integer", "minimum": 1, "maximum": 365, "description": "How far back to count XP (default 7)."}
                }
            }),
        ),
        ToolSpec::new(
            "remember",
            "Ask to remember something lasting the user said about how they play (\"I hate Agility\", \"I play \
             on mobile\", \"I don't want to do the Wilderness\"). The user approves it first. Don't use it for \
             questions or one-off requests.",
            json!({
                "type": "object",
                "properties": {
                    "note": {"type": "string", "description": "A short note in the third person, e.g. \"Doesn't like Agility\"."}
                },
                "required": ["note"]
            }),
        ),
        ToolSpec::new(
            "wiki_search",
            "Search the Old School RuneScape Wiki for anything else: quests, bosses, monsters, locations, \
             game mechanics. Returns page titles, links and a short summary.",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "What to search for."}
                },
                "required": ["query"]
            }),
        ),
    ]
}

fn str_arg<'v>(args: &'v Value, key: &str) -> Option<&'v str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn intensity_name(i: Intensity) -> &'static str {
    match i {
        Intensity::Low => "low effort",
        Intensity::Moderate => "moderate effort",
        Intensity::High => "high effort",
    }
}

fn requirement_json(c: &Checked) -> Value {
    let mut out = Map::new();
    out.insert("requirement".into(), c.label.clone().into());
    match &c.check {
        Check::Met => {
            out.insert("state".into(), "met".into());
        }
        Check::Unmet { missing, .. } => {
            out.insert("state".into(), "not met".into());
            out.insert("missing".into(), missing.clone().into());
        }
        Check::Unknown { reason } => {
            out.insert("state".into(), "unknown".into());
            out.insert("reason".into(), reason.clone().into());
        }
    }
    Value::Object(out)
}

fn method_json(e: &Evaluation) -> Map<String, Value> {
    let mut out = Map::new();
    out.insert("name".into(), e.method.name.clone().into());
    if let Some(how) = &e.method.how {
        out.insert("how".into(), how.clone().into());
    }
    if let Some(gp) = e.gp_per_hour() {
        out.insert("gp_per_hour".into(), gp.into());
        let each: f64 = e.each.iter().map(|l| l.total).sum();
        out.insert(
            format!("profit_per_{}", singular(&e.method.action)),
            (each.round() as i64).into(),
        );
    }
    if let Some(p) = e.profit {
        if p.cost_per_hour > 0 {
            out.insert(
                "cash_to_buy_an_hour_of_supplies".into(),
                p.cost_per_hour.into(),
            );
        }
        if let Some(why) = p.limited_by {
            out.insert(
                "per_hour_limited_by".into(),
                format!(
                    "{why}: about {} {} an hour",
                    p.actions_per_hour.round(),
                    e.method.action
                )
                .into(),
            );
        }
    }
    out.insert("effort".into(), intensity_name(e.method.intensity).into());
    out.insert("category".into(), e.method.category.clone().into());
    if !e.warnings.is_empty() {
        out.insert("warnings".into(), json!(e.warnings));
    }
    out.insert("wiki".into(), e.method.wiki.clone().into());
    out
}

impl Assistant<'_> {
    async fn get_player(&self, args: &Value) -> Result<ToolOutput, String> {
        let own = self.player.as_deref();
        let name = match str_arg(args, "name") {
            Some(n) => n,
            None => self.own_name()?,
        };
        let is_self = own.is_some_and(|o| o.eq_ignore_ascii_case(name));
        let player = self
            .hub
            .player(name, Refresh::IfStale)
            .await
            .map_err(|e| store_message(&e, name))?;
        let sync = self
            .hub
            .wikisync(name, Refresh::IfStale)
            .await
            .ok()
            .and_then(|f| f.value);
        let members = if is_self { self.members } else { true };
        let account = money::Account::new(&player.value, sync.as_ref(), members);

        let mut levels = Map::new();
        let mut unranked = Vec::new();
        for skill in player.value.skills.iter().filter(|s| s.name != "Overall") {
            match account.level(&skill.name) {
                Some(level) => {
                    levels.insert(skill.name.clone(), level.into());
                }
                None => unranked.push(skill.name.clone()),
            }
        }
        let mut out = Map::new();
        out.insert("name".into(), player.value.name.clone().into());
        out.insert("combat_level".into(), account.combat.value.into());
        if !account.combat.exact {
            out.insert(
                "combat_level_note".into(),
                "estimated: some combat skills aren't ranked".into(),
            );
        }
        if let Some(total) = player.value.overall().and_then(|o| o.level) {
            out.insert("total_level".into(), total.into());
        }
        out.insert("levels".into(), Value::Object(levels));
        if !unranked.is_empty() {
            out.insert("unknown_levels".into(), json!(unranked));
        }
        if is_self {
            out.insert(
                "membership".into(),
                if self.members {
                    "member"
                } else {
                    "free-to-play"
                }
                .into(),
            );
        }
        match &sync {
            Some(sync) => {
                let done = sync
                    .quests
                    .values()
                    .filter(|q| **q == osrs_data::QuestState::Done)
                    .count();
                let started = sync
                    .quests
                    .values()
                    .filter(|q| **q == osrs_data::QuestState::Started)
                    .count();
                out.insert(
                    "quests".into(),
                    json!({"completed": done, "in_progress": started, "source": "WikiSync"}),
                );
            }
            None => {
                out.insert(
                    "quests".into(),
                    "unknown: this player doesn't share quest data through WikiSync".into(),
                );
            }
        }
        let mut kills: Vec<_> = player
            .value
            .ranked_activities()
            .filter_map(|a| Some((a.name.clone(), a.score?)))
            .collect();
        kills.sort_by_key(|k| std::cmp::Reverse(k.1));
        if !kills.is_empty() {
            let map: Map<String, Value> = kills
                .into_iter()
                .take(20)
                .map(|(n, s)| (n, s.into()))
                .collect();
            out.insert("kill_counts_and_activities".into(), Value::Object(map));
        }
        out.insert(
            "updated".into(),
            describe_age(player.fetched_at, now()).into(),
        );
        let total = player
            .value
            .overall()
            .and_then(|o| o.level)
            .map(|t| format!(" · total {t}"))
            .unwrap_or_default();
        Ok(ToolOutput {
            summary: format!(
                "{} · combat {}{total}",
                player.value.name, account.combat.value
            ),
            content: Value::Object(out),
        })
    }

    async fn money_methods(&self, args: &Value) -> Result<ToolOutput, String> {
        let name = self.own_name()?;
        let f2p = args.get("f2p").and_then(Value::as_bool).unwrap_or(false);
        let members = self.members && !f2p;
        let data =
            money_feature::load(self.hub, name, members, Refresh::IfStale, self.include_wiki)
                .await
                .map_err(|e| store_message(&e, name))?;
        let filter = Filter {
            max_intensity: args
                .get("afk")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                .then_some(Intensity::Low),
            min_gp_per_hour: args.get("min_gp_per_hour").and_then(Value::as_i64),
        };
        let category = str_arg(args, "category");
        let methods: Vec<_> = data
            .methods
            .into_iter()
            .filter(|m| category.is_none_or(|c| m.category.eq_ignore_ascii_case(c)))
            .collect();
        let report = money::rank(
            &methods,
            &data.account,
            &data.prices,
            &GeTax::default(),
            &filter,
        );
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(5) as usize;
        let goal_skills =
            crate::journal::goal_skills(self.hub, name, self.members, &self.entered_levels).await;
        let goal_of = |e: &Evaluation| trains_goal(&e.method, &goal_skills);

        let available: Vec<Value> = report
            .available
            .iter()
            .take(limit)
            .map(|e| {
                let mut m = method_json(e);
                m.insert("why".into(), e.why.clone().into());
                if let Some(skill) = goal_of(e) {
                    m.insert("trains_your_goal_skill".into(), skill.into());
                }
                Value::Object(m)
            })
            .collect();
        let unconfirmed: Vec<Value> = report
            .unconfirmed
            .iter()
            .take(3)
            .map(|e| {
                let mut m = method_json(e);
                let unknown: Vec<&str> = e
                    .requirements
                    .iter()
                    .filter(|c| matches!(c.check, Check::Unknown { .. }))
                    .map(|c| c.label.as_str())
                    .collect();
                m.insert("cannot_confirm".into(), json!(unknown));
                Value::Object(m)
            })
            .collect();
        let nearly: Vec<Value> = report
            .nearly
            .iter()
            .take(3)
            .map(|e| {
                let mut m = method_json(e);
                if let Some(n) = &e.nearly {
                    m.insert("still_needs".into(), n.clone().into());
                }
                Value::Object(m)
            })
            .collect();

        let summary = match report.available.first() {
            Some(best) => format!(
                "{} methods · best: {} {}/hr",
                report.available.len(),
                best.method.name,
                gp(best.gp_per_hour().unwrap_or_default())
            ),
            None => "No methods matched".to_string(),
        };
        let mut out = Map::new();
        out.insert("player".into(), data.player.value.name.clone().into());
        out.insert("available_now".into(), Value::Array(available));
        if !unconfirmed.is_empty() {
            out.insert("possible_but_unconfirmed".into(), Value::Array(unconfirmed));
        }
        if !nearly.is_empty() {
            out.insert("almost_unlocked".into(), Value::Array(nearly));
        }
        out.insert(
            "prices_updated".into(),
            describe_age(data.prices_fetched_at, now()).into(),
        );
        if data.sync.is_none() {
            out.insert(
                "note".into(),
                "Quest requirements can't be checked because the player doesn't use WikiSync."
                    .into(),
            );
        }
        Ok(ToolOutput {
            content: Value::Object(out),
            summary,
        })
    }

    async fn find_item(
        &self,
        query: &str,
    ) -> Result<(osrs_data::ItemMapping, Vec<String>), String> {
        let found = self
            .hub
            .search_items(query, 4)
            .await
            .map_err(|e| format!("Couldn't load the item list: {e}"))?;
        let mut found = found.into_iter();
        let Some(best) = found.next() else {
            return Err(format!("No tradeable item matches \"{query}\"."));
        };
        let others = if best.name.eq_ignore_ascii_case(query) {
            Vec::new()
        } else {
            found.map(|i| i.name).collect()
        };
        Ok((best, others))
    }

    async fn price_lookup(&self, args: &Value) -> Result<ToolOutput, String> {
        let query = str_arg(args, "item").ok_or("missing item")?;
        let (item, others) = self.find_item(query).await?;
        let view = self
            .hub
            .price(item.id, Refresh::IfStale)
            .await
            .map_err(|e| format!("Couldn't get prices: {e}"))?;
        let mut out = Map::new();
        out.insert("item".into(), item.name.clone().into());
        let buy = view.latest.and_then(|l| l.high);
        let sell = view.latest.and_then(|l| l.low);
        match buy {
            Some(b) => out.insert("instant_buy_price".into(), b.into()),
            None => out.insert("instant_buy_price".into(), "unknown".into()),
        };
        match sell {
            Some(s) => out.insert("instant_sell_price".into(), s.into()),
            None => out.insert("instant_sell_price".into(), "unknown".into()),
        };
        if let (Some(buy), Some(sell)) = (buy, sell) {
            // A flip buys with an offer at the instant-sell price and sells
            // with an offer at the instant-buy price.
            out.insert(
                "flip_margin_after_tax".into(),
                GeTax::default().margin(sell, buy).into(),
            );
            out.insert(
                "flip_margin_means".into(),
                format!("buy with an offer at {sell}, sell with an offer at {buy}, minus GE tax")
                    .into(),
            );
        }
        if let Some(hour) = view.hour {
            out.insert("traded_last_hour".into(), hour.total_volume().into());
            if let Some(v) = hour.avg_high_price {
                out.insert(
                    "average_instant_buy_last_hour".into(),
                    (v.round() as i64).into(),
                );
            }
            if let Some(v) = hour.avg_low_price {
                out.insert(
                    "average_instant_sell_last_hour".into(),
                    (v.round() as i64).into(),
                );
            }
        }
        if let Some(limit) = item.limit {
            out.insert("buy_limit_per_4_hours".into(), limit.into());
        }
        out.insert(
            "updated".into(),
            describe_age(view.latest_fetched_at, now()).into(),
        );
        out.insert("wiki".into(), item.wiki_url().into());
        if !others.is_empty() {
            out.insert("other_matches".into(), json!(others));
        }
        let summary = match buy {
            Some(b) => format!("{} · {}", item.name, gp(b as i64)),
            None => format!("{} · no recent trades", item.name),
        };
        Ok(ToolOutput {
            content: Value::Object(out),
            summary,
        })
    }

    async fn item_info(&self, args: &Value) -> Result<ToolOutput, String> {
        let query = str_arg(args, "item").ok_or("missing item")?;
        let (item, others) = self.find_item(query).await?;
        let mut out = Map::new();
        out.insert("item".into(), item.name.clone().into());
        if let Some(examine) = &item.examine {
            out.insert("examine".into(), examine.clone().into());
        }
        out.insert("members_only".into(), item.members.into());
        if let Some(v) = item.highalch {
            out.insert("high_alch_value".into(), v.into());
        }
        if let Some(v) = item.lowalch {
            out.insert("low_alch_value".into(), v.into());
        }
        if let Some(limit) = item.limit {
            out.insert("buy_limit_per_4_hours".into(), limit.into());
        }
        // High alchemy profit: alch value minus the item and a nature rune.
        if let Some(high_alch) = item.highalch
            && let Ok(view) = self.hub.price(item.id, Refresh::IfStale).await
            && let Some(buy) = view.latest.and_then(|l| l.high)
            && let Some(nature) = self.nature_rune_price().await
        {
            out.insert(
                "high_alch_profit".into(),
                (high_alch as i64 - buy as i64 - nature as i64).into(),
            );
            out.insert("instant_buy_price".into(), buy.into());
            out.insert("nature_rune_price".into(), nature.into());
        }
        out.insert("wiki".into(), item.wiki_url().into());
        if !others.is_empty() {
            out.insert("other_matches".into(), json!(others));
        }
        let summary = match item.highalch {
            Some(h) => format!("{} · high alch {}", item.name, gp(h as i64)),
            None => item.name.clone(),
        };
        Ok(ToolOutput {
            content: Value::Object(out),
            summary,
        })
    }

    async fn nature_rune_price(&self) -> Option<u64> {
        let items = self.hub.search_items("Nature rune", 1).await.ok()?;
        let rune = items.into_iter().find(|i| i.name == "Nature rune")?;
        let view = self.hub.price(rune.id, Refresh::IfStale).await.ok()?;
        view.latest.and_then(|l| l.high)
    }

    async fn check_requirements(&self, args: &Value) -> Result<ToolOutput, String> {
        let query = str_arg(args, "method").ok_or("missing method")?;
        let name = self.own_name()?;
        let data = money_feature::load(
            self.hub,
            name,
            self.members,
            Refresh::IfStale,
            self.include_wiki,
        )
        .await
        .map_err(|e| store_message(&e, name))?;
        let mut matches = best_methods(&data.methods, query);
        if matches.is_empty() {
            return Err(format!(
                "No money-making method matches \"{query}\". Use money_methods to list them, or wiki_search for other topics."
            ));
        }
        let method = matches.remove(0);
        let eval = money::evaluate(method, &data.account, &data.prices, &GeTax::default());
        let mut out = method_json(&eval);
        let status = match eval.status {
            Status::Available => "can do it now",
            Status::Unconfirmed => "probably, but some requirements can't be checked",
            Status::Locked => "not yet",
        };
        out.insert("can_do".into(), status.into());
        out.insert(
            "requirements".into(),
            eval.requirements.iter().map(requirement_json).collect(),
        );
        if !eval.recommended.is_empty() {
            out.insert(
                "recommended".into(),
                eval.recommended.iter().map(requirement_json).collect(),
            );
        }
        if eval.method.requires.is_empty() {
            out.insert("requirements".into(), "none".into());
        }
        // The player's levels in the skills involved, so the answer can say
        // "you have 72" without guessing.
        let mut skills = Vec::new();
        for req in eval.method.requires.iter().chain(&eval.method.recommended) {
            skill_names(req, &mut skills);
        }
        let levels: Map<String, Value> = skills
            .into_iter()
            .map(|s| {
                let level = data
                    .account
                    .level(&s)
                    .map(Value::from)
                    .unwrap_or("unknown".into());
                (s, level)
            })
            .collect();
        if !levels.is_empty() {
            out.insert("your_levels".into(), Value::Object(levels));
        }
        if eval.method.members && !self.members {
            out.insert("members_only".into(), true.into());
        }
        if eval.method.source == Source::Wiki {
            out.insert(
                "data_note".into(),
                "imported from the wiki automatically; requirements may be incomplete".into(),
            );
        }
        if !matches.is_empty() {
            out.insert(
                "other_matches".into(),
                matches.iter().take(3).map(|m| m.name.clone()).collect(),
            );
        }
        let summary = format!("{} · {}", eval.method.name, status);
        Ok(ToolOutput {
            content: Value::Object(out),
            summary,
        })
    }

    async fn training_methods(&self, args: &Value) -> Result<ToolOutput, String> {
        use osrs_engine::training::{Goal, Query};
        let name = self.own_name()?;
        let skill = match str_arg(args, "skill") {
            Some(s) => Some(
                crate::training::skill_name(s)
                    .ok_or_else(|| format!("\"{s}\" isn't a skill name."))?
                    .to_string(),
            ),
            None => None,
        };
        let goal = match str_arg(args, "goal") {
            Some("xp") => Goal::Xp,
            _ => Goal::Profit,
        };
        let max_loss = args
            .get("max_loss_per_xp")
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .max(0.0);
        let f2p = args.get("f2p").and_then(Value::as_bool).unwrap_or(false);
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(6) as usize;
        let query = Query {
            skill: skill.clone(),
            goal,
            max_loss_per_xp: max_loss,
            lookahead_levels: 5,
        };
        let view = crate::training::training_report(
            self.hub,
            name,
            self.members && !f2p,
            &query,
            Refresh::IfStale,
        )
        .await
        .map_err(|e| store_message(&e, name))?;
        let r = &view.report;

        let mut out = Map::new();
        out.insert("player".into(), view.player.clone().into());
        if let Some(skill) = &view.skill {
            out.insert("skill".into(), skill.clone().into());
            out.insert(
                "your_level".into(),
                view.level.map(Value::from).unwrap_or("unknown".into()),
            );
        }
        out.insert(
            "goal".into(),
            match goal {
                Goal::Profit => "most GP per hour",
                Goal::Xp => "most XP per hour",
            }
            .into(),
        );
        out.insert("allowed_loss_per_xp".into(), round1(max_loss).into());
        out.insert(
            "options".into(),
            r.options
                .iter()
                .take(limit)
                .map(|o| training_json(o, false))
                .collect(),
        );
        if r.options.len() > limit {
            out.insert("more_options".into(), (r.options.len() - limit).into());
        }
        if !r.unlocks_soon.is_empty() {
            out.insert(
                "unlocks_soon".into(),
                r.unlocks_soon
                    .iter()
                    .take(3)
                    .map(|o| training_json(o, true))
                    .collect(),
            );
        }
        if r.options.is_empty() {
            out.insert(
                "note".into(),
                if max_loss == 0.0 {
                    "Nothing the user can make breaks even at today's prices. Try again with a small max_loss_per_xp (e.g. 2) to find the cheapest training."
                } else {
                    "Nothing the user can make fits within that loss."
                }
                .into(),
            );
        }
        out.insert(
            "how_to_read".into(),
            "result says whether each option makes or costs money overall. profit_each and the per-hour \
             numbers assume buying and selling instantly (cautious prices: the worse of the last trade and the \
             last hour's average). profit_each_with_offers is what patient GE offers at the offer prices would \
             make instead, if they fill. Materials are bought and products \
             sold on the GE after tax. Per-hour figures are estimates including bank trips, capped by GE \
             buy limits and how much sells. Recipes don't list quest requirements."
                .into(),
        );
        if !r.unknown_levels.is_empty() {
            out.insert("skipped_unknown_levels".into(), json!(r.unknown_levels));
        }
        out.insert(
            "prices_updated".into(),
            describe_age(view.prices_fetched_at, now()).into(),
        );
        let summary = match r.options.first() {
            Some(best) => format!(
                "{} options · best: {} {}",
                r.options.len(),
                best.name,
                match goal {
                    Goal::Xp => best
                        .xp_per_hour
                        .map(|x| format!("{} XP/hr", gp(x.round() as i64))),
                    Goal::Profit => best
                        .gp_per_hour
                        .map(|g| format!("{}/hr", gp(g.round() as i64))),
                }
                .unwrap_or_else(|| format!("{:+.1} gp/xp", best.gp_per_xp))
            ),
            None => "Nothing pays for itself".to_string(),
        };
        Ok(ToolOutput {
            content: Value::Object(out),
            summary,
        })
    }

    async fn load_plan(
        &self,
        args: &Value,
        default_target: u32,
    ) -> Result<crate::plan::PlanView, String> {
        let name = self.own_name()?;
        let skill = str_arg(args, "skill").ok_or("missing skill")?;
        if crate::training::skill_name(skill).is_none() {
            return Err(format!("\"{skill}\" isn't a skill name."));
        }
        let target = args
            .get("target_level")
            .and_then(Value::as_u64)
            .map(|t| t as u32)
            .unwrap_or(default_target);
        crate::plan::training_plan(self.hub, name, self.members, skill, target)
            .await
            .map_err(|e| store_message(&e, name))
    }

    async fn training_plan(&self, args: &Value) -> Result<ToolOutput, String> {
        let view = self.load_plan(args, 99).await?;
        let plan_json = |p: &osrs_engine::planner::Plan| {
            let route: Vec<Value> = p
                .segments
                .iter()
                .map(|s| match &s.method {
                    Some(m) => json!({
                        "method": m.name,
                        "levels": format!("{}-{}", s.from_level, s.to_level),
                        "hours": round1(s.hours.unwrap_or_default()),
                        "xp_per_hour_at_start": (m.xp_per_hour(s.from_level).round() as i64),
                        "effort": intensity_name(m.intensity),
                    }),
                    None => json!({
                        "method": "no method in the app's data for these levels",
                        "levels": format!("{}-{}", s.from_level, s.to_level),
                    }),
                })
                .collect();
            let mut out = Map::new();
            out.insert("total_hours".into(), round1(p.hours).into());
            if p.gp >= 0.0 {
                out.insert("total_profit".into(), (p.gp.round() as i64).into());
            } else {
                out.insert("total_cost".into(), (-p.gp.round() as i64).into());
            }
            out.insert("route".into(), Value::Array(route));
            if p.incomplete {
                out.insert(
                    "note".into(),
                    "Some levels have no method in the data; hours cover the rest only.".into(),
                );
            }
            Value::Object(out)
        };
        let mut out = Map::new();
        out.insert("skill".into(), view.skill.clone().into());
        out.insert("current_level".into(), view.current_level.into());
        out.insert("target_level".into(), view.target_level.into());
        out.insert("xp_needed".into(), view.xp_needed.into());
        if view.methods == 0 {
            out.insert(
                "note".into(),
                format!(
                    "The app has no training methods for {} yet, only the XP needed.",
                    view.skill
                )
                .into(),
            );
        } else {
            out.insert("fastest".into(), plan_json(&view.fastest));
            out.insert("cheapest".into(), plan_json(&view.cheapest));
            out.insert("most_afk".into(), plan_json(&view.afk));
        }
        if !view.unlocks.is_empty() {
            out.insert(
                "unlocks_soon".into(),
                view.unlocks
                    .iter()
                    .map(|u| {
                        json!({
                            "method": u.method.name,
                            "levels_away": u.levels_away,
                            "xp_per_hour": u.xp_per_hour.round() as i64,
                            "best_now_xp_per_hour": u.best_now_xp_per_hour.round() as i64,
                        })
                    })
                    .collect(),
            );
        }
        if !view.excluded.is_empty() {
            out.insert(
                "left_out".into(),
                view.excluded
                    .iter()
                    .map(|e| format!("{} ({})", e.name, e.reason))
                    .collect(),
            );
        }
        out.insert(
            "how_to_read".into(),
            "Hours assume the XP rates in the wiki's training guides (with the gear they assume) or the app's \
             estimate for crafting-type recipes. Profit or cost is at today's GE prices."
                .into(),
        );
        let summary = if view.methods == 0 {
            format!(
                "{} {}→{} · no methods yet",
                view.skill, view.current_level, view.target_level
            )
        } else {
            format!(
                "{} {}→{} · fastest {:.1} h",
                view.skill, view.current_level, view.target_level, view.fastest.hours
            )
        };
        Ok(ToolOutput {
            content: Value::Object(out),
            summary,
        })
    }

    async fn gear_context(&self, args: &Value) -> Result<crate::gear::Context, String> {
        let name = self.own_name()?;
        let setup = crate::gear::Setup {
            player: name.to_string(),
            members: self.members,
            gear: self.gear.clone(),
            combat: self.combat.clone(),
            on_slayer_task: args
                .get("on_slayer_task")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            entered_levels: self.entered_levels.clone(),
        };
        crate::gear::load(self.hub, &setup)
            .await
            .map_err(|e| store_message(&e, name))
    }

    async fn dps(&self, args: &Value) -> Result<ToolOutput, String> {
        let query = str_arg(args, "monster").ok_or("missing monster")?;
        let ctx = self.gear_context(args).await?;
        if ctx.gear.items.is_empty() {
            return Err("The user hasn't saved their gear yet. Ask them to add it on the Gear screen, or what they wear.".into());
        }
        let monster = ctx.monster(query).map_err(|e| e.to_string())?;
        let style_json = |d: &osrs_engine::dps::Dps| {
            json!({
                "style": d.style.name,
                "attack_type": format!("{:?}", d.style.attack_type).to_lowercase(),
                "spell": d.spell,
                "max_hit": d.max_hit,
                "hit_chance_percent": round1(d.hit_chance * 100.0),
                "dps": (d.dps * 100.0).round() / 100.0,
                "seconds_to_kill": d.seconds_to_kill.round() as i64,
            })
        };
        let styles = osrs_engine::dps::all_styles(&ctx.levels, &ctx.gear, &ctx.buffs, &monster);
        let mut out = Map::new();
        out.insert(
            "monster".into(),
            json!({"name": monster.name, "version": monster.version, "hitpoints": monster.hitpoints}),
        );
        out.insert(
            "gear".into(),
            ctx.gear.items.values().map(|i| i.name.clone()).collect(),
        );
        out.insert(
            "styles".into(),
            styles.iter().take(3).map(style_json).collect(),
        );
        if let Some(best) = styles.first()
            && !best.effects.is_empty()
        {
            out.insert("applied".into(), json!(best.effects));
        }
        let swaps: Vec<String> = args
            .get("with_items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();
        if !swaps.is_empty() {
            let gear = ctx.with_items(&swaps).map_err(|e| e.to_string())?;
            if let Some(d) = ctx.dps(&gear, &monster) {
                out.insert(
                    "with_items".into(),
                    json!({"items": swaps, "best": style_json(&d),
                           "dps_change": ((d.dps - styles.first().map(|s| s.dps).unwrap_or(0.0)) * 100.0).round() / 100.0}),
                );
            }
        }
        out.insert(
            "assuming".into(),
            crate::gear::buffs_summary(&ctx.buffs).into(),
        );
        if !ctx.notes.is_empty() {
            out.insert("notes".into(), json!(ctx.notes));
        }
        if !ctx.unknown_items.is_empty() {
            out.insert("ignored_unknown_items".into(), json!(ctx.unknown_items));
        }
        out.insert(
            "not_counted".into(),
            "special attacks, set effects such as Inquisitor's or Obsidian, the twisted bow's scaling".into(),
        );
        let summary = match styles.first() {
            Some(b) => format!("{} · {:.2} DPS, max hit {}", monster.name, b.dps, b.max_hit),
            None => monster.name.clone(),
        };
        Ok(ToolOutput {
            content: Value::Object(out),
            summary,
        })
    }

    async fn gear_upgrades(&self, args: &Value) -> Result<ToolOutput, String> {
        let query = str_arg(args, "monster").ok_or("missing monster")?;
        let budget = args.get("budget").and_then(Value::as_f64).unwrap_or(10e6);
        let ctx = self.gear_context(args).await?;
        let monster = ctx.monster(query).map_err(|e| e.to_string())?;
        let class = str_arg(args, "style")
            .and_then(crate::gear::class_named)
            .unwrap_or_else(|| ctx.current_class());
        let view = crate::gear::best_setup(self.hub, &ctx, &monster, budget, class)
            .await
            .map_err(|e| e.to_string())?;
        let s = &view.setup;
        let changes: Vec<Value> = s
            .changes
            .iter()
            .map(|c| {
                let mut m = Map::new();
                m.insert("slot".into(), format!("{:?}", c.slot).to_lowercase().into());
                m.insert("buy".into(), c.item.name.clone().into());
                m.insert("price".into(), (c.buy_price.round() as i64).into());
                if c.slot == osrs_engine::dps::Slot::Ammo {
                    m.insert(
                        "quantity".into(),
                        (osrs_engine::gear::AMMO_STACK as i64).into(),
                    );
                }
                if let Some(r) = &c.replaces {
                    m.insert("replaces".into(), r.clone().into());
                    m.insert(
                        "replaced_item_sells_for".into(),
                        (c.resale.round() as i64).into(),
                    );
                }
                m.insert(
                    "dps_added".into(),
                    ((c.dps_gain * 100.0).round() / 100.0).into(),
                );
                let unknown: Vec<&str> = c
                    .requirements
                    .iter()
                    .filter(|r| !r.check.is_met())
                    .map(|r| r.label.as_str())
                    .collect();
                if !unknown.is_empty() {
                    m.insert("requirements_unknown".into(), json!(unknown));
                }
                Value::Object(m)
            })
            .collect();
        let summary = format!(
            "{} {} setup · {:.2} → {:.2} DPS",
            monster.name,
            format!("{class:?}").to_lowercase(),
            s.dps_before,
            s.dps_after
        );
        Ok(ToolOutput {
            content: json!({
                "monster": monster.name,
                "style": format!("{class:?}").to_lowercase(),
                "budget": budget.round() as i64,
                "dps_now": (s.dps_before * 100.0).round() / 100.0,
                "dps_with_setup": (s.dps_after * 100.0).round() / 100.0,
                "net_cost": s.net_cost.round() as i64,
                "buy": changes,
                "best_attack_style": s.best_style.as_ref().map(|b| b.style.name.clone()),
                "spell": s.best_style.as_ref().and_then(|b| b.spell.clone()),
                "assuming": view.buffs,
                "notes": view.notes,
            }),
            summary,
        })
    }

    fn setup(&self, on_task: bool) -> Result<crate::gear::Setup, String> {
        Ok(crate::gear::Setup {
            player: self.own_name()?.to_string(),
            members: self.members,
            gear: self.gear.clone(),
            combat: self.combat.clone(),
            on_slayer_task: on_task,
            entered_levels: self.entered_levels.clone(),
        })
    }

    async fn boss_readiness(&self, args: &Value) -> Result<ToolOutput, String> {
        use osrs_engine::bosses::Verdict;
        let boss = str_arg(args, "boss").ok_or("missing boss")?;
        let style = str_arg(args, "style").and_then(crate::gear::class_named);
        let setup = self.setup(false)?;
        let views = crate::journal::readiness(self.hub, &setup, Some(boss), style)
            .await
            .map_err(|e| e.to_string())?;
        let v = views.into_iter().next().ok_or("no boss")?;
        let r = &v.readiness;
        let verdict = match r.verdict {
            Verdict::Ready => "ready",
            Verdict::Almost => "almost ready",
            Verdict::NotYet => "not ready yet",
        };
        let gaps: Vec<String> = r
            .level_gaps
            .iter()
            .map(|g| match g.have {
                Some(h) => format!(
                    "{} {} more (you have {h}, {} recommended)",
                    g.recommended - h,
                    g.skill,
                    g.recommended
                ),
                None => format!("{}: level unknown ({} recommended)", g.skill, g.recommended),
            })
            .collect();
        let mut out = Map::new();
        out.insert("boss".into(), r.boss.name.clone().into());
        out.insert("verdict".into(), verdict.into());
        if let Some(s) = r.style {
            out.insert(
                "judged_for_style".into(),
                format!("{s:?}").to_lowercase().into(),
            );
        }
        if !r.missing.is_empty() {
            out.insert("missing_requirements".into(), json!(r.missing));
        }
        if !r.unconfirmed.is_empty() {
            out.insert("cannot_confirm".into(), json!(r.unconfirmed));
        }
        if !gaps.is_empty() {
            out.insert("recommended_levels_short".into(), json!(gaps));
        }
        if !r.check_yourself.is_empty() {
            out.insert("check_yourself".into(), json!(r.check_yourself));
        }
        out.insert(
            "kill_count".into(),
            r.kills
                .map(Value::from)
                .unwrap_or("none on the hiscores".into()),
        );
        if let Some(d) = &v.dps {
            out.insert(
                "with_saved_gear".into(),
                json!({"dps": (d.dps * 100.0).round() / 100.0, "seconds_to_kill": d.seconds_to_kill.round() as i64, "style": d.style.name}),
            );
        } else if self.gear.is_empty() {
            out.insert(
                "with_saved_gear".into(),
                "no gear saved (the Gear screen)".into(),
            );
        }
        out.insert("notes".into(), json!(r.boss.notes));
        out.insert("wiki".into(), r.boss.wiki.clone().into());
        Ok(ToolOutput {
            summary: format!("{} · {verdict}", r.boss.name),
            content: Value::Object(out),
        })
    }

    async fn progress(&self, args: &Value) -> Result<ToolOutput, String> {
        let name = self.own_name()?;
        let days = args.get("days").and_then(Value::as_u64).unwrap_or(7) as u32;
        let goals =
            crate::journal::goal_progress(self.hub, name, self.members, &self.entered_levels)
                .await
                .map_err(|e| store_message(&e, name))?;
        let history = crate::journal::progress(self.hub, name, days).map_err(|e| e.to_string())?;
        let goal_list: Vec<Value> = goals
            .iter()
            .map(|g| {
                json!({
                    "goal": g.progress.label,
                    "done": g.progress.done,
                    "percent": g.progress.fraction.map(|f| (f * 100.0).round() as i64),
                    "detail": g.progress.detail,
                })
            })
            .collect();
        let mut out = Map::new();
        out.insert(
            "goals".into(),
            if goal_list.is_empty() {
                "none set (the Goals screen)".into()
            } else {
                Value::Array(goal_list)
            },
        );
        match &history.gains {
            Some(g) => {
                out.insert(
                    format!("xp_gained_last_{days}_days"),
                    json!({
                        "total": g.total,
                        "by_skill": g.skills.iter().take(6).map(|(s, x)| json!({"skill": s, "xp": x})).collect::<Vec<_>>(),
                        "levels_gained": g.levels.iter().map(|(s, l)| json!({"skill": s, "levels": l})).collect::<Vec<_>>(),
                    }),
                );
            }
            None => {
                out.insert(
                    "xp_history".into(),
                    "not enough saved snapshots yet: the app saves one each time it fetches fresh stats".into(),
                );
            }
        }
        let summary = match &history.gains {
            Some(g) => format!(
                "{} goals · +{} XP in {days} days",
                goals.len(),
                gp(g.total as i64)
            ),
            None => format!("{} goals", goals.len()),
        };
        Ok(ToolOutput {
            content: Value::Object(out),
            summary,
        })
    }

    async fn remember(&self, args: &Value) -> Result<ToolOutput, String> {
        let note = str_arg(args, "note").ok_or("missing note")?;
        let note: String = note.chars().take(140).collect();
        let id = self
            .hub
            .store()
            .add_note(&note, false, now())
            .map_err(|e| e.to_string())?;
        Ok(ToolOutput {
            content: json!({
                "saved": "waiting for the user to approve it",
                "note": note,
                "note_id": id,
            }),
            summary: format!("Remember: {note}?"),
        })
    }

    async fn wiki_search(&self, args: &Value) -> Result<ToolOutput, String> {
        let query = str_arg(args, "query").ok_or("missing query")?;
        let found = self
            .hub
            .wiki_search(query)
            .await
            .map_err(|e| format!("Couldn't search the wiki: {e}"))?;
        if found.value.is_empty() {
            return Err(format!("The wiki has no pages matching \"{query}\"."));
        }
        let results: Vec<Value> = found
            .value
            .iter()
            .map(|p| json!({"title": p.title, "url": p.url, "summary": p.extract}))
            .collect();
        let summary = found
            .value
            .iter()
            .map(|p| p.title.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        Ok(ToolOutput {
            content: json!({ "results": results }),
            summary,
        })
    }
}

/// "hides" -> "hide", "bars made" -> "bar_made", for a field name.
fn singular(action: &str) -> String {
    let first = action.split_whitespace().next().unwrap_or("action");
    let one = first.strip_suffix('s').unwrap_or(first);
    let rest: Vec<&str> = action.split_whitespace().skip(1).collect();
    std::iter::once(one)
        .chain(rest)
        .collect::<Vec<_>>()
        .join("_")
        .to_lowercase()
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn training_json(o: &osrs_engine::training::TrainingOption, locked: bool) -> Value {
    let mut m = Map::new();
    m.insert("make".into(), o.name.clone().into());
    m.insert("level".into(), o.level.into());
    if locked && let Some(missing) = &o.missing {
        m.insert("still_needs".into(), missing.clone().into());
    }
    // Spelled out both ways: small models misread the sign of one number.
    if o.gp_per_xp >= 0.0 {
        m.insert("result".into(), "makes money".into());
        m.insert("profit_per_xp".into(), round1(o.gp_per_xp).into());
    } else {
        m.insert("result".into(), "costs money".into());
        m.insert("loss_per_xp".into(), round1(-o.gp_per_xp).into());
    }
    if o.profit_per_action >= 0.0 {
        m.insert(
            "profit_each".into(),
            (o.profit_per_action.round() as i64).into(),
        );
    } else {
        m.insert(
            "loss_each".into(),
            (-o.profit_per_action.round() as i64).into(),
        );
    }
    m.insert("xp_each".into(), round1(o.xp_per_action).into());
    match (o.xp_per_hour, o.gp_per_hour) {
        (Some(xp), Some(gp)) => {
            m.insert("xp_per_hour".into(), (xp.round() as i64).into());
            if gp >= 0.0 {
                m.insert("profit_per_hour".into(), (gp.round() as i64).into());
            } else {
                m.insert("loss_per_hour".into(), (-gp.round() as i64).into());
            }
        }
        _ => {
            m.insert("per_hour".into(), "unknown speed".into());
        }
    }
    if let Some(why) = &o.limited_by {
        m.insert("per_hour_limited_by".into(), why.clone().into());
    }
    if !locked {
        let materials: Vec<Value> = o
            .materials
            .iter()
            .map(|p| {
                let mut b = Map::new();
                b.insert("item".into(), p.item.clone().into());
                b.insert("quantity_each_time".into(), round1(p.quantity).into());
                b.insert("instant_buy_price".into(), (p.price.round() as i64).into());
                if let Some(offer) = p.offer_price {
                    b.insert("buy_offer_price".into(), (offer.round() as i64).into());
                }
                if let Some(limit) = p.buy_limit {
                    b.insert("buy_limit_per_4_hours".into(), limit.into());
                }
                Value::Object(b)
            })
            .collect();
        m.insert("buy".into(), Value::Array(materials));
        let mut sell = Map::new();
        sell.insert("item".into(), o.product.item.clone().into());
        sell.insert(
            "quantity_each_time".into(),
            round1(o.product.quantity).into(),
        );
        sell.insert(
            "instant_sell_price".into(),
            (o.product.price.round() as i64).into(),
        );
        if let Some(offer) = o.product.offer_price {
            sell.insert("sell_offer_price".into(), (offer.round() as i64).into());
        }
        m.insert("sell".into(), Value::Object(sell));
        if let Some(p) = o.offer_profit_per_action {
            m.insert("profit_each_with_offers".into(), (p.round() as i64).into());
        }
        m.insert(
            "product_traded_last_hour".into(),
            o.product_traded_last_hour.into(),
        );
        let mut needs: Vec<String> = o.also_needs.clone();
        needs.extend(o.tools.iter().cloned());
        needs.extend(o.facility.iter().cloned());
        if !needs.is_empty() {
            m.insert("also_needs".into(), json!(needs));
        }
        if !o.warnings.is_empty() {
            m.insert("warnings".into(), json!(o.warnings));
        }
    }
    m.insert("wiki".into(), o.wiki.clone().into());
    Value::Object(m)
}

/// The goal skill a money method trains, judged by the skills it requires
/// (crafting blood runes needs Runecraft, so it trains Runecraft).
pub fn trains_goal(method: &money::Method, goal_skills: &[String]) -> Option<String> {
    let mut skills = Vec::new();
    for r in &method.requires {
        skill_names(r, &mut skills);
    }
    let combat = [
        "attack",
        "strength",
        "defence",
        "hitpoints",
        "ranged",
        "magic",
        "prayer",
    ];
    skills
        .into_iter()
        .filter(|s| !(method.category == "Combat" && combat.contains(&s.to_lowercase().as_str())))
        .find(|s| goal_skills.iter().any(|g| g.eq_ignore_ascii_case(s)))
}

fn skill_names(req: &money::Requirement, out: &mut Vec<String>) {
    match req {
        money::Requirement::Skill { skill, .. } => {
            if !out.iter().any(|s| s.eq_ignore_ascii_case(skill)) {
                out.push(skill.clone());
            }
        }
        money::Requirement::AnyOf { any_of } => any_of.iter().for_each(|r| skill_names(r, out)),
        _ => {}
    }
}

fn simplify(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Methods whose names best match `query`, best first.
fn best_methods<'m>(methods: &'m [money::Method], query: &str) -> Vec<&'m money::Method> {
    let q = simplify(query);
    let q_words: Vec<&str> = q.split(' ').filter(|w| w.len() > 1).collect();
    let mut scored: Vec<(u32, &money::Method)> = methods
        .iter()
        .filter_map(|m| {
            let name = simplify(&m.name);
            let score = if name == q {
                1000
            } else if name.contains(&q) {
                500 - name.len().min(400) as u32
            } else {
                let hits = q_words
                    .iter()
                    .filter(|w| name.split(' ').any(|n| n.starts_with(*w)))
                    .count();
                if hits == 0 || hits * 2 < q_words.len() {
                    return None;
                }
                (hits * 50) as u32
            };
            // Prefer hand-checked methods on a tie.
            let bonus = if m.source == Source::Curated { 1 } else { 0 };
            Some((score * 2 + bonus, m))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    scored.into_iter().map(|(_, m)| m).collect()
}

/// A short description of the player for the system prompt, so the model
/// can answer simple questions without a tool call.
pub async fn player_summary(hub: &Hub, player: Option<&str>, members: bool) -> String {
    let Some(name) = player.filter(|p| !p.trim().is_empty()) else {
        return "No player is set yet. If they ask about their account, tell them to enter their RuneScape name in Settings.".into();
    };
    let membership = if members { "member" } else { "free-to-play" };
    let Ok(fresh) = hub.player(name, Refresh::IfStale).await else {
        return format!(
            "The player is {name} ({membership}). Their stats couldn't be loaded just now."
        );
    };
    let sync = hub
        .wikisync(name, Refresh::IfStale)
        .await
        .ok()
        .and_then(|f| f.value);
    let account = money::Account::new(&fresh.value, sync.as_ref(), members);
    let mut skills: Vec<(String, u32)> = fresh
        .value
        .skills
        .iter()
        .filter(|s| s.name != "Overall")
        .filter_map(|s| Some((s.name.clone(), account.level(&s.name)?)))
        .collect();
    skills.sort_by_key(|s| std::cmp::Reverse(s.1));
    let top: Vec<String> = skills
        .iter()
        .take(5)
        .map(|(n, l)| format!("{n} {l}"))
        .collect();
    let total = fresh
        .value
        .overall()
        .and_then(|o| o.level)
        .map(|t| format!(", total level {t}"))
        .unwrap_or_default();
    let quests = if sync.is_some() {
        "Quest and diary progress is known (WikiSync)."
    } else {
        "Quest progress is unknown (no WikiSync), so quest requirements show as unknown."
    };
    let mut text = format!(
        "The player is {} ({membership}, normal account). Combat level {}{total}. Highest skills: {}. {quests}",
        fresh.value.name,
        account.combat.value,
        top.join(", ")
    );
    if let Ok(goals) = crate::journal::goals(hub)
        && !goals.is_empty()
    {
        let all = osrs_engine::bosses::bosses().unwrap_or_default();
        let list: Vec<String> = goals
            .iter()
            .map(|(_, g)| {
                let p = osrs_engine::goals::progress(g, &fresh.value, &account, &all);
                if p.detail.is_empty() {
                    p.label
                } else {
                    format!("{} ({})", p.label, p.detail)
                }
            })
            .collect();
        text.push_str(&format!(
            " Their goals: {}. When it fits the question, prefer suggestions that move toward these goals and say so.",
            list.join("; ")
        ));
    }
    let notes = crate::journal::approved_notes(hub);
    if !notes.is_empty() {
        text.push_str(&format!(
            " Things they told you about how they play: {}.",
            notes.join("; ")
        ));
    }
    text
}

/// The system prompt: who the assistant is and the grounding rules.
pub fn system_prompt(summary: &str) -> String {
    format!(
        "You are OSRS Local Helper, a friendly assistant for one Old School RuneScape account.\n\
         \n\
         {summary}\n\
         \n\
         Rules:\n\
         - Use a tool for anything about this account, item prices, items, money making or requirements. Don't answer those from memory.\n\
         - Only state numbers (GP, prices, levels, XP, kill counts) that appear in a tool result or above. Never estimate or invent a number. If you don't have it, say you don't know.\n\
         - Don't do your own maths (differences, totals, per-dose prices) and don't quote level requirements from memory. Give the tool's numbers as they are, or look the requirement up.\n\
         - If a tool says a requirement is unknown, say it's unknown. Never assume it's met.\n\
         - When you recommend something, include its wiki link from the tool result.\n\
         - If a follow-up needs data you don't have above, call a tool instead of guessing.\n\
         - For a named money-making method, use check_requirements, not wiki_search: it has this account's numbers.\n\
         - For reaching a level (\"how do I get 99 fishing\"), use training_plan and compare its three plans.\n\
         - For bosses (\"am I ready for X\"), use boss_readiness. For goals and recent XP, use progress.\n\
         - If the user tells you something lasting about how they like to play, offer to remember it with remember.\n\
         - For gear and damage, use dps (current gear, or with_items to compare) and gear_upgrades (best buys for a budget).\n\
         - When the user asks how to do a method or whether to go for it, give concrete steps from the tool result: what to buy and how many (mind the buy limit), the instant price versus a cheaper buy offer, the tools or facility needed, and what to sell for. Say that prices move, and to check the Prices screen before buying a lot.\n\
         - Think it through like an experienced player. For training while making money, use training_methods (leave skill out to search every skill rather than asking which one); if nothing fits, call it again allowing a small loss or with goal xp, and weigh the trade-offs (GP per hour vs XP per hour, market warnings, what it needs) before recommending.\n\
         - Keep answers short: a few sentences or a short list. Write GP like 1.2M or 450K.\n\
         - Only normal accounts are supported, not ironman modes."
    )
}

/// A slash command typed in the chat. These run a tool directly, without the
/// model, so they work with no model at all.
#[derive(Debug, Clone, PartialEq)]
pub enum Slash {
    Help,
    Player(Option<String>),
    Money { afk: bool, f2p: bool },
    Price(String),
    Item(String),
    Wiki(String),
    Train { skill: Option<String>, xp: bool },
    Plan { skill: String, target: u32 },
}

impl Slash {
    /// Parse `/money afk`, `/price abyssal whip`, ... `None` if `text`
    /// isn't a slash command; `Some(Err)` if it's one used wrongly.
    pub fn parse(text: &str) -> Option<Result<Slash, String>> {
        let text = text.trim();
        let rest = text.strip_prefix('/')?;
        let (cmd, arg) = rest.split_once(' ').unwrap_or((rest, ""));
        let arg = arg.trim();
        let need = |what: &str, usage: &str| {
            if arg.is_empty() {
                Err(format!("Tell me which {what}, like `{usage}`."))
            } else {
                Ok(arg.to_string())
            }
        };
        Some(match cmd.to_ascii_lowercase().as_str() {
            "help" | "?" => Ok(Slash::Help),
            "player" | "stats" => Ok(Slash::Player((!arg.is_empty()).then(|| arg.to_string()))),
            "money" | "gp" => {
                let words: Vec<String> = arg.split_whitespace().map(str::to_lowercase).collect();
                Ok(Slash::Money {
                    afk: words.iter().any(|w| w == "afk"),
                    f2p: words.iter().any(|w| w == "f2p"),
                })
            }
            "price" | "ge" => need("item", "/price abyssal whip").map(Slash::Price),
            "item" | "alch" => need("item", "/item rune platebody").map(Slash::Item),
            "wiki" => need("page", "/wiki vorkath").map(Slash::Wiki),
            "plan" => {
                let words: Vec<&str> = arg.split_whitespace().collect();
                let target = words.last().and_then(|w| w.parse::<u32>().ok());
                let skill =
                    words[..words.len().saturating_sub(target.is_some() as usize)].join(" ");
                match (crate::training::skill_name(&skill), target) {
                    (Some(skill), Some(target)) => Ok(Slash::Plan {
                        skill: skill.to_string(),
                        target,
                    }),
                    _ => Err("Tell me the skill and level, like `/plan woodcutting 99`.".into()),
                }
            }
            "train" => {
                let words: Vec<&str> = arg.split_whitespace().collect();
                let xp = words.iter().any(|w| w.eq_ignore_ascii_case("xp"));
                let skill: Vec<&str> = words
                    .iter()
                    .filter(|w| !w.eq_ignore_ascii_case("xp"))
                    .copied()
                    .collect();
                let skill = (!skill.is_empty()).then(|| skill.join(" "));
                match &skill {
                    Some(s) if crate::training::skill_name(s).is_none() => {
                        Err(format!("\"{s}\" isn't a skill. Try `/train fletching`."))
                    }
                    _ => Ok(Slash::Train { skill, xp }),
                }
            }
            other => Err(format!(
                "I don't know /{other}. Type /help to see the commands."
            )),
        })
    }

    pub fn tool(&self) -> Option<(&'static str, Value)> {
        Some(match self {
            Slash::Help => return None,
            Slash::Player(name) => ("get_player", json!({ "name": name })),
            Slash::Money { afk, f2p } => ("money_methods", json!({"afk": afk, "f2p": f2p})),
            Slash::Price(item) => ("price_lookup", json!({ "item": item })),
            Slash::Item(item) => ("item_info", json!({ "item": item })),
            Slash::Wiki(q) => ("wiki_search", json!({ "query": q })),
            Slash::Plan { skill, target } => (
                "training_plan",
                json!({"skill": skill, "target_level": target}),
            ),
            Slash::Train { skill, xp } => (
                "training_methods",
                json!({"skill": skill, "goal": if *xp { "xp" } else { "profit" }}),
            ),
        })
    }
}

pub const SLASH_HELP: &str = "These work without the AI model:\n\
- `/money` best money makers for you (add `afk` or `f2p`)\n\
- `/price <item>` live GE price\n\
- `/item <item>` alch values and item facts\n\
- `/player [name]` stats for you or someone else\n\
- `/plan <skill> <level>` fastest, cheapest and most AFK way there\n\
- `/train <skill>` train without losing money (add `xp` for fastest XP)\n\
- `/wiki <topic>` search the wiki";

/// Run a slash command and write the result as short Markdown.
pub async fn run_slash(assistant: &Assistant<'_>, slash: &Slash) -> Result<String, String> {
    let Some((tool, args)) = slash.tool() else {
        return Ok(SLASH_HELP.to_string());
    };
    let args = osrs_llm::schema::validate(
        &specs()
            .into_iter()
            .find(|s| s.function.name == tool)
            .map(|s| s.function.parameters)
            .unwrap_or_default(),
        args,
    )?;
    let out = assistant.call(tool, args).await?;
    Ok(render(tool, &out.content))
}

fn num(v: &Value) -> Option<i64> {
    v.as_i64()
}

/// Markdown for a tool result, for slash commands.
pub fn render(tool: &str, v: &Value) -> String {
    let s = |key: &str| v.get(key).and_then(Value::as_str).unwrap_or_default();
    let mut out = String::new();
    match tool {
        "get_player" => {
            out.push_str(&format!("**{}** · combat {}", s("name"), v["combat_level"]));
            if let Some(t) = v.get("total_level") {
                out.push_str(&format!(" · total {t}"));
            }
            out.push('\n');
            if let Some(levels) = v["levels"].as_object() {
                let line: Vec<String> = levels.iter().map(|(k, l)| format!("{k} {l}")).collect();
                out.push_str(&format!("\n{}\n", line.join(" · ")));
            }
            if let Some(q) = v.get("quests").and_then(Value::as_object) {
                out.push_str(&format!(
                    "\nQuests: {} done, {} in progress (WikiSync)\n",
                    q["completed"], q["in_progress"]
                ));
            }
            if let Some(kc) = v
                .get("kill_counts_and_activities")
                .and_then(Value::as_object)
            {
                let line: Vec<String> =
                    kc.iter().take(6).map(|(k, n)| format!("{k} {n}")).collect();
                out.push_str(&format!("\nTop activities: {}\n", line.join(" · ")));
            }
        }
        "money_methods" => {
            let list = |key: &str, out: &mut String| {
                for m in v.get(key).and_then(Value::as_array).into_iter().flatten() {
                    let gp_hr = m
                        .get("gp_per_hour")
                        .and_then(num)
                        .map(gp)
                        .unwrap_or("?".into());
                    let extra = m
                        .get("why")
                        .or_else(|| m.get("still_needs"))
                        .and_then(Value::as_str)
                        .map(|w| format!(" · {w}"))
                        .unwrap_or_default();
                    out.push_str(&format!(
                        "- [{}]({}) **{gp_hr}/hr**{extra}\n",
                        m["name"].as_str().unwrap_or_default(),
                        m["wiki"].as_str().unwrap_or_default()
                    ));
                }
            };
            out.push_str("**Available now**\n");
            list("available_now", &mut out);
            if v.get("available_now")
                .and_then(Value::as_array)
                .is_some_and(Vec::is_empty)
            {
                out.push_str("- Nothing matched.\n");
            }
            if v.get("possible_but_unconfirmed").is_some() {
                out.push_str("\n**Check these first** (some requirements can't be confirmed)\n");
                list("possible_but_unconfirmed", &mut out);
            }
            if v.get("almost_unlocked").is_some() {
                out.push_str("\n**Almost there**\n");
                list("almost_unlocked", &mut out);
            }
            out.push_str(&format!("\nPrices updated {}.", s("prices_updated")));
        }
        "price_lookup" => {
            let price = |key: &str| v.get(key).and_then(num).map(gp).unwrap_or("unknown".into());
            out.push_str(&format!("**[{}]({})**\n\n", s("item"), s("wiki")));
            out.push_str(&format!(
                "- Instant buy: {}\n- Instant sell: {}\n",
                price("instant_buy_price"),
                price("instant_sell_price")
            ));
            if v.get("flip_margin_after_tax").is_some() {
                out.push_str(&format!(
                    "- Flip margin after tax: {}\n",
                    price("flip_margin_after_tax")
                ));
            }
            if let Some(n) = v.get("traded_last_hour").and_then(Value::as_u64) {
                out.push_str(&format!(
                    "- Traded last hour: {}\n",
                    crate::format::thousands(n)
                ));
            }
            if let Some(n) = v.get("buy_limit_per_4_hours") {
                out.push_str(&format!("- Buy limit: {n} per 4 hours\n"));
            }
            out.push_str(&format!("\nUpdated {}.", s("updated")));
        }
        "item_info" => {
            out.push_str(&format!("**[{}]({})**\n\n", s("item"), s("wiki")));
            if !s("examine").is_empty() {
                out.push_str(&format!("*{}*\n\n", s("examine")));
            }
            let value = |key: &str| v.get(key).and_then(num).map(gp);
            if let Some(h) = value("high_alch_value") {
                out.push_str(&format!("- High alch: {h}\n"));
            }
            if let Some(l) = value("low_alch_value") {
                out.push_str(&format!("- Low alch: {l}\n"));
            }
            if let Some(p) = value("high_alch_profit") {
                out.push_str(&format!(
                    "- High alch profit (after item and nature rune): {p}\n"
                ));
            }
            out.push_str(&format!(
                "- Members only: {}\n",
                if v["members_only"].as_bool() == Some(true) {
                    "yes"
                } else {
                    "no"
                }
            ));
        }
        "training_methods" => {
            let what = match v.get("skill").and_then(Value::as_str) {
                Some(skill) => format!("{skill} (level {})", v["your_level"]),
                None => "every skill".into(),
            };
            out.push_str(&format!("**Training {what} without losing money**\n"));
            let line = |o: &Value, out: &mut String| {
                let gp_hr = o
                    .get("profit_per_hour")
                    .and_then(num)
                    .or_else(|| o.get("loss_per_hour").and_then(num).map(|l| -l));
                let per_hour = match (gp_hr, o.get("xp_per_hour").and_then(num)) {
                    (Some(g), Some(x)) => format!("{}/hr · {} XP/hr", gp(g), gp(x)),
                    _ => "speed varies".into(),
                };
                let per_xp = o
                    .get("profit_per_xp")
                    .and_then(Value::as_f64)
                    .or_else(|| o.get("loss_per_xp").and_then(Value::as_f64).map(|l| -l))
                    .unwrap_or_default();
                let extra = o
                    .get("still_needs")
                    .and_then(Value::as_str)
                    .map(|n| format!(" · needs {n}"))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "- [{}]({}) lvl {} · **{per_xp:+} gp/xp** · {per_hour}{extra}\n",
                    o["make"].as_str().unwrap_or_default(),
                    o["wiki"].as_str().unwrap_or_default(),
                    o["level"],
                ));
            };
            for o in v["options"].as_array().into_iter().flatten() {
                line(o, &mut out);
            }
            if v["options"].as_array().is_some_and(Vec::is_empty) {
                out.push_str("- Nothing you can make breaks even at today's prices.\n");
            }
            if let Some(soon) = v.get("unlocks_soon").and_then(Value::as_array) {
                out.push_str("\n**Unlocks soon**\n");
                for o in soon {
                    line(o, &mut out);
                }
            }
            out.push_str(&format!(
                "\nGP/XP of 0 or more pays for itself. Estimates per hour include bank trips. Prices updated {}.",
                s("prices_updated")
            ));
        }
        "training_plan" => {
            out.push_str(&format!(
                "**{} {} → {}** · {} XP to go\n",
                s("skill"),
                v["current_level"],
                v["target_level"],
                crate::format::thousands(v["xp_needed"].as_u64().unwrap_or_default())
            ));
            for (key, label) in [
                ("fastest", "Fastest"),
                ("cheapest", "Cheapest"),
                ("most_afk", "Most AFK"),
            ] {
                let Some(p) = v.get(key) else { continue };
                let money = p
                    .get("total_profit")
                    .and_then(num)
                    .map(|g| format!("+{}", gp(g)))
                    .or_else(|| {
                        p.get("total_cost")
                            .and_then(num)
                            .map(|c| format!("-{}", gp(c)))
                    })
                    .unwrap_or_default();
                let route: Vec<String> = p["route"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|r| {
                        format!(
                            "{} ({})",
                            r["method"].as_str().unwrap_or_default(),
                            r["levels"].as_str().unwrap_or_default()
                        )
                    })
                    .collect();
                out.push_str(&format!(
                    "\n- **{label}:** {} h · {money} gp\n  {}\n",
                    p["total_hours"],
                    route.join(" → ")
                ));
            }
            if let Some(note) = v.get("note").and_then(Value::as_str) {
                out.push_str(&format!("\n{note}\n"));
            }
        }
        "wiki_search" => {
            for r in v["results"].as_array().into_iter().flatten() {
                out.push_str(&format!(
                    "**[{}]({})**\n{}\n\n",
                    r["title"].as_str().unwrap_or_default(),
                    r["url"].as_str().unwrap_or_default(),
                    r["summary"].as_str().unwrap_or_default()
                ));
            }
        }
        _ => out = v.to_string(),
    }
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slash_parsing() {
        assert_eq!(Slash::parse("hello"), None);
        assert_eq!(Slash::parse("/help"), Some(Ok(Slash::Help)));
        assert_eq!(
            Slash::parse("/money AFK"),
            Some(Ok(Slash::Money {
                afk: true,
                f2p: false
            }))
        );
        assert_eq!(
            Slash::parse("/price  abyssal whip "),
            Some(Ok(Slash::Price("abyssal whip".into())))
        );
        assert_eq!(Slash::parse("/player"), Some(Ok(Slash::Player(None))));
        assert!(matches!(Slash::parse("/price"), Some(Err(_))));
        assert!(matches!(Slash::parse("/dance"), Some(Err(_))));
        assert_eq!(
            Slash::parse("/train fletch xp"),
            Some(Ok(Slash::Train {
                skill: Some("fletch".into()),
                xp: true
            }))
        );
        assert!(matches!(Slash::parse("/train dancing"), Some(Err(_))));
        assert_eq!(
            Slash::parse("/plan wc 99"),
            Some(Ok(Slash::Plan {
                skill: "Woodcutting".into(),
                target: 99
            }))
        );
        assert!(matches!(Slash::parse("/plan woodcutting"), Some(Err(_))));
    }

    #[test]
    fn specs_are_valid_for_the_validator() {
        for spec in specs() {
            assert_eq!(
                spec.function.parameters["type"], "object",
                "{}",
                spec.function.name
            );
            // Every spec must accept an empty or minimal call shape.
            let _ = osrs_llm::schema::validate(&spec.function.parameters, json!({}));
        }
    }

    #[test]
    fn method_matching() {
        let methods = money::curated().unwrap();
        let first = |q: &str| best_methods(&methods, q).first().map(|m| m.name.clone());
        assert!(first("vorkath").unwrap().starts_with("Killing Vorkath"));
        assert_eq!(first("killing zulrah").as_deref(), Some("Killing Zulrah"));
        assert!(
            first("blood runes")
                .unwrap()
                .to_lowercase()
                .contains("blood")
        );
        assert_eq!(first("xyzzy"), None);
    }
}
