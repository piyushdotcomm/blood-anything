# textcli

A tiny demo CLI used by the whole-app front door example in Blood-Anything.
It imports the unit in `src/textlib.js`.

```sh
$ node cli.mjs slugify Hello World
$ node cli.mjs slugify "  Mixed CASE  text "
$ node cli.mjs count one two three
$ node cli.mjs --version
```

Anything else prints a usage line on stderr and exits 2.
