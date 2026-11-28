# Bosses

One file per boss, for the readiness check ("am I ready for Vorkath?").
Requirements and recommended levels are copied from the boss's wiki strategy
guide (linked in each file). `requires` blocks the verdict; `recommended`
levels decide Ready / Almost / Not yet. A recommendation with a `style` only
counts for that style.

```toml
name = "Vorkath"
wiki = "https://oldschool.runescape.wiki/w/Vorkath/Strategies"
monster = "Vorkath"          # the wiki monster, for a DPS estimate with your gear
kill_count = "Vorkath"       # the hiscores activity name
members = true
styles = ["ranged", "melee"] # styles the guide covers
requires = [{ quest = "Dragon Slayer II", why = "to reach Ungael" }]
recommended = [
  { skill = "Ranged", level = 85, style = "ranged" },
  { skill = "Defence", level = 75 },
]
notes = ["Needs antifire and anti-venom."]
```

**Licence:** derived from the [Old School RuneScape Wiki](https://oldschool.runescape.wiki/),
CC BY-NC-SA 3.0, like `data/money`.
