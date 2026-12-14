# IANA time zone data

`tzdb.bin` contains UTC offset transitions and zone aliases from IANA tzdb
2026c for 1970 through 2100, inclusive. The IANA distribution is in the
public domain. The binary groups aliases with the same transition history.

Source distribution: https://www.iana.org/time-zones

Regenerate after installing the intended version of tzdata and its
corresponding `zdump`. The output embeds the version from `tzdata.zi`.

```sh
rustc --edition 2024 tools/update-tzdb.rs -o /tmp/cdelta-update-tzdb
/tmp/cdelta-update-tzdb
```
