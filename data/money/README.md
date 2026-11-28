# Money-making methods

Each `.toml` file here is one money-making method the engine can rank. They're
written by hand, and every number is checked against the OSRS Wiki guide the
file links to.

**Licence:** this folder is derived from the [Old School RuneScape Wiki](https://oldschool.runescape.wiki/)
and is licensed [CC BY-NC-SA 3.0](https://creativecommons.org/licenses/by-nc-sa/3.0/),
like the wiki itself. That's different from the code, which is MIT OR Apache-2.0.
Credit goes to the wiki's editors.

The app can also import the wiki's whole money-making guide list on your own
computer (`osrs data update`). Those imports are never committed here.

## Adding a method (no Rust needed)

Copy a similar file, rename it after the wiki page (lowercase, dashes), and fill it in:

```toml
name = "Tanning green dragonhide"
wiki = "https://oldschool.runescape.wiki/w/Money_making_guide/Tanning_green_dragonhide"
category = "Processing"        # Skilling, Processing, Collecting, Combat
members = true
intensity = "low"              # low, moderate or high
actions_per_hour = 3500
action = "hides"               # what one action is, for display
how = "Buy green dragonhides, pay a tanner 20 gp each to turn them into leather, and sell the leather."
                               # one or two sentences, in your own words

# Hard requirements. The method is only suggested when all of them are met.
requires = [
  { skill = "Herblore", level = 25 },
  { quest = "Druidic Ritual" },
  { quest = "The Giant Dwarf", started = true },   # started is enough
  { combat = 40 },                                 # combat level
  { diary = "Varrock", tier = "Elite" },
  { any_of = [{ combat = 80 }, { skill = "Ranged", level = 60 }] },
]

# Shown to the player, but doesn't block the method.
recommended = [
  { skill = "Prayer", level = 25, why = "Protect Item" },
]

[[input]]                       # bought at the GE price
item = "Green dragonhide"       # exact Grand Exchange name
per_action = 1                  # or per_hour = ...

[[input]]
item = "Coins"
per_action = 20
value = 1                       # a fixed value instead of a GE price

[[output]]                      # sold at the GE price, minus tax
item = "Green dragon leather"
per_action = 1
```

Run `cargo test -p osrs-engine` to check your file: the tests make sure every
file parses and that every item name matches a real Grand Exchange item.
