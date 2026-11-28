# Training methods

One file per skill. Each method lists the level it starts at, how intense
it is, and its XP per hour at several levels; the planner interpolates
between them. Rates come from the linked OSRS Wiki training guide and assume
the gear that guide assumes.

Skills that make things (Crafting, Fletching, Smithing, Cooking, Herblore and
so on) don't need a file: the planner prices every wiki recipe for them.

**Licence:** like `data/money`, this folder is derived from the
[Old School RuneScape Wiki](https://oldschool.runescape.wiki/) and is licensed
[CC BY-NC-SA 3.0](https://creativecommons.org/licenses/by-nc-sa/3.0/).

## Format

```toml
skill = "Woodcutting"
guide = "https://oldschool.runescape.wiki/w/Pay-to-play_Woodcutting_training"

[[method]]
name = "Cutting teak trees"
level = 35                    # first level it can be used
intensity = "low"             # low, moderate or high (how much attention)
xp_each = 85                  # XP per item, when there's a product to sell
rates = [[35, 34000], [41, 42000], [99, 93000]]   # [level, XP per hour]
sell = "Teak logs"            # optional: sold, one per xp_each
requires = [{ quest = "Bone Voyage" }]            # same format as data/money
note = "Drops the logs."
```

Only add a method when the guide gives its rate at more than one level, or
gives one rate for the whole range. A single rate measured at 99 would make
early levels look far faster than they are.
