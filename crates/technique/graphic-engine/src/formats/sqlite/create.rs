//! What a `CREATE TABLE` or a `CREATE INDEX` of a `SQLite` file's schema says: a table's columns, the one that holds the
//! row's id, the keys `SQLite` made indexes for; an index's columns. The statements are kept as they were written:
//! names in quotes, comments, constraints beside a column or after them all
//! (<https://www.sqlite.org/lang_createtable.html>).

/// A piece of a statement, its comments left out
#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    /// A name, a keyword or a number, as it is written
    Word(String),
    /// What quotes hold (`"…"`, `` `…` ``, `[…]`, `'…'`): a name or a text, never a keyword
    Quoted(String),
    Open,
    Close,
    Comma,
}

impl Token {
    /// Whether this is the keyword `word` (in lower case)
    fn is(&self, word: &str) -> bool {
        matches!(self, Self::Word(text) if text.eq_ignore_ascii_case(word))
    }

    /// The name it is; None for punctuation
    fn name(&self) -> Option<&str> {
        match self {
            Self::Word(text) | Self::Quoted(text) => Some(text),
            Self::Open | Self::Close | Self::Comma => None,
        }
    }
}

/// The pieces of a statement
fn tokens(sql: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut rest = sql.trim_start();

    while let Some(first) = rest.chars().next() {
        let length = match first {
            '(' => {
                out.push(Token::Open);
                1
            }
            ')' => {
                out.push(Token::Close);
                1
            }
            ',' => {
                out.push(Token::Comma);
                1
            }
            '-' if rest.starts_with("--") => rest.find('\n').unwrap_or(rest.len()),
            '/' if rest.starts_with("/*") => rest.find("*/").map_or(rest.len(), |end| end + 2),
            '"' | '`' | '\'' | '[' => {
                let (text, length) = quoted(rest, if first == '[' { ']' } else { first });

                out.push(Token::Quoted(text));
                length
            }
            _ => {
                let length = rest
                    .find(|c: char| c.is_whitespace() || "(),\"`'[".contains(c))
                    .unwrap_or(rest.len());

                out.push(Token::Word(rest[..length].to_owned()));
                length
            }
        };

        rest = rest[length..].trim_start();
    }

    out
}

/// The text in quotes `rest` starts with, up to `close` (doubled, it is part of the text), and the bytes it takes with
/// its quotes
fn quoted(rest: &str, close: char) -> (String, usize) {
    let mut text = String::new();
    let mut characters = rest.char_indices().skip(1).peekable();

    while let Some((at, c)) = characters.next() {
        if c != close {
            text.push(c);
        } else if characters.next_if(|&(_, next)| next == close).is_some() {
            text.push(close);
        } else {
            return (text, at + 1);
        }
    }

    (text, rest.len())
}

/// The parts between the first parentheses of `tokens`, split at their own commas, and what follows the parentheses
fn parts(tokens: &[Token]) -> (Vec<&[Token]>, &[Token]) {
    let Some(open) = tokens.iter().position(|token| *token == Token::Open) else {
        return (Vec::new(), &[]);
    };
    let inside = &tokens[open + 1..];
    let mut parts = Vec::new();
    let mut start = 0;
    let mut depth = 0;

    for (i, token) in inside.iter().enumerate() {
        match token {
            Token::Open => depth += 1,
            Token::Close if depth == 0 => {
                parts.push(&inside[start..i]);

                return (parts, &inside[i + 1..]);
            }
            Token::Close => depth -= 1,
            Token::Comma if depth == 0 => {
                parts.push(&inside[start..i]);
                start = i + 1;
            }
            Token::Comma | Token::Word(_) | Token::Quoted(_) => {}
        }
    }
    parts.push(&inside[start..]);

    (parts, &[])
}

/// Whether `tokens` hold the keywords `first` and `second` one after the other
fn has_pair(tokens: &[Token], first: &str, second: &str) -> bool {
    tokens.windows(2).any(|pair| pair[0].is(first) && pair[1].is(second))
}

/// Whether `tokens` name another collation than the binary one, `SQLite`'s own
fn has_collation(tokens: &[Token]) -> bool {
    tokens
        .windows(2)
        .any(|pair| pair[0].is("collate") && !pair[1].name().is_some_and(|name| name.eq_ignore_ascii_case("binary")))
}

/// A column of an index or of a key
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct KeyColumn {
    name: String,
    descending: bool,
    /// Compared otherwise than by its bytes
    collated: bool,
}

impl KeyColumn {
    /// The column a part of an index's list is; None for an expression
    fn read(part: &[Token]) -> Option<Self> {
        let (first, rest) = part.split_first()?;

        if rest.contains(&Token::Open) {
            return None;
        }

        Some(Self {
            name: first.name()?.to_owned(),
            descending: rest.iter().any(|token| token.is("desc")),
            collated: has_collation(rest),
        })
    }
}

/// The columns of a list; None if one is an expression
fn key_columns(parts: &[&[Token]]) -> Option<Vec<KeyColumn>> {
    parts.iter().map(|part| KeyColumn::read(part)).collect()
}

/// What a `CREATE INDEX` says of an index of every row on columns
pub(super) struct Index {
    pub(super) columns: Vec<KeyColumn>,
}

impl Index {
    /// None for an index on an expression, or of some rows only (`WHERE`)
    pub(super) fn read(sql: &str) -> Option<Self> {
        let tokens = tokens(sql);
        let (parts, after) = parts(&tokens);

        if after.iter().any(|token| token.is("where")) {
            return None;
        }

        Some(Self {
            columns: key_columns(&parts)?,
        })
    }
}

/// A column of a table
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Column {
    /// Its name, as it is written
    pub(super) name: String,
    /// Declared of the type `INTEGER`, exactly
    integer: bool,
    /// Compared otherwise than by its bytes
    collated: bool,
}

/// A `PRIMARY KEY` or `UNIQUE` constraint
#[derive(Clone, Debug, PartialEq, Eq)]
struct Key {
    columns: Vec<KeyColumn>,
    primary: bool,
    /// Written beside its column, rather than after them all
    beside_column: bool,
}

/// What a `CREATE TABLE` says
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct TableStatement {
    pub(super) columns: Vec<Column>,
    keys: Vec<Key>,
    pub(super) without_rowid: bool,
}

/// The keywords a table's own constraint starts with
const CONSTRAINTS: [&str; 5] = ["constraint", "primary", "unique", "check", "foreign"];

/// The keywords that follow a column's type
const AFTER_TYPE: [&str; 11] = [
    "constraint",
    "primary",
    "not",
    "null",
    "unique",
    "check",
    "default",
    "collate",
    "references",
    "generated",
    "as",
];

impl TableStatement {
    pub(super) fn read(sql: &str) -> Self {
        let tokens = tokens(sql);
        let (parts, after) = parts(&tokens);
        let mut statement = Self {
            without_rowid: has_pair(after, "without", "rowid"),
            ..Self::default()
        };

        for part in parts {
            let Some(first) = part.first() else {
                continue;
            };

            if CONSTRAINTS.iter().any(|word| first.is(word)) {
                statement.add_constraint(part);
            } else if let Some(name) = first.name() {
                statement.add_column(name, &part[1..]);
            }
        }

        statement
    }

    /// A constraint of the table, `CONSTRAINT <name>` before it or not: kept if it is a key
    fn add_constraint(&mut self, part: &[Token]) {
        let constraint = if part[0].is("constraint") {
            part.get(2..).unwrap_or_default()
        } else {
            part
        };
        let primary = constraint.first().is_some_and(|token| token.is("primary"));

        if !primary && !constraint.first().is_some_and(|token| token.is("unique")) {
            return;
        }
        if let Some(columns) = key_columns(&parts(constraint).0) {
            self.keys.push(Key {
                columns,
                primary,
                beside_column: false,
            });
        }
    }

    /// A column and what is `declared` after its name: its type, its constraints
    fn add_column(&mut self, name: &str, declared: &[Token]) {
        let ends_type = |token: &Token| AFTER_TYPE.iter().any(|word| token.is(word));
        let type_length = declared.iter().position(ends_type).unwrap_or(declared.len());
        let primary = has_pair(declared, "primary", "key");
        let collated = has_collation(declared);

        self.columns.push(Column {
            name: name.to_owned(),
            integer: matches!(&declared[..type_length], [kind] if kind.name().is_some_and(|name| name.eq_ignore_ascii_case("integer"))),
            collated,
        });

        let key = |primary: bool, descending: bool| Key {
            columns: vec![KeyColumn {
                name: name.to_owned(),
                descending,
                collated,
            }],
            primary,
            beside_column: true,
        };

        if primary {
            self.keys.push(key(true, has_pair(declared, "key", "desc")));
        }
        // A key of its own: on the row's id, only this one has an index
        if declared.iter().any(|token| token.is("unique")) {
            self.keys.push(key(false, false));
        }
    }

    fn column(&self, name: &str) -> Option<usize> {
        self.columns
            .iter()
            .position(|column| column.name.eq_ignore_ascii_case(name))
    }

    /// The column that holds the row's id: the primary key of one column of type `INTEGER`, wherever the constraint is
    /// written (<https://www.sqlite.org/lang_createtable.html#rowids_and_the_integer_primary_key>)
    pub(super) fn rowid_alias(&self) -> Option<usize> {
        self.keys.iter().find_map(|key| self.alias_of(key))
    }

    /// The column that holds the row's id if `key` makes it so
    fn alias_of(&self, key: &Key) -> Option<usize> {
        let [column] = &key.columns[..] else {
            return None;
        };
        let at = self.column(&column.name)?;
        // `INTEGER PRIMARY KEY DESC` beside a column does not make it so: a mistake `SQLite` keeps for its older files
        let makes_alias = key.primary && !(key.beside_column && column.descending);

        (makes_alias && !self.without_rowid && self.columns[at].integer).then_some(at)
    }

    /// The columns of the indexes `SQLite` made itself for this table's keys, in the order it numbers them: a key on
    /// the row's id needs none, one repeated has the first one's
    pub(super) fn automatic_indexes(&self) -> Vec<&[KeyColumn]> {
        let mut indexes: Vec<&[KeyColumn]> = Vec::new();

        for key in self.keys.iter().filter(|key| self.alias_of(key).is_none()) {
            let same = |index: &&[KeyColumn]| {
                index.len() == key.columns.len()
                    && index
                        .iter()
                        .zip(&key.columns)
                        .all(|(a, b)| a.name.eq_ignore_ascii_case(&b.name) && a.collated == b.collated)
            };

            if !indexes.iter().any(same) {
                indexes.push(&key.columns);
            }
        }

        indexes
    }

    pub(super) fn primary_key(&self) -> Option<&[KeyColumn]> {
        self.keys
            .iter()
            .find(|key| key.primary)
            .map(|key| key.columns.as_slice())
    }

    /// Whether an index on `key` finds a row by the values of `columns`: it starts with them, ascending and compared by
    /// their bytes
    pub(super) fn finds(&self, key: &[KeyColumn], columns: &[&str]) -> bool {
        columns.len() <= key.len()
            && columns.iter().zip(key).all(|(name, held)| {
                let collated = held.collated || self.column(name).is_some_and(|at| self.columns[at].collated);

                held.name.eq_ignore_ascii_case(name) && !held.descending && !collated
            })
    }

    /// For a table `WITHOUT ROWID`, the column of each value of its entries: its primary key's columns, each once, then
    /// the others in their order (<https://www.sqlite.org/fileformat2.html#representation_of_without_rowid_tables>);
    /// None for another table
    pub(super) fn entry_columns(&self) -> Option<Vec<usize>> {
        if !self.without_rowid {
            return None;
        }

        let key = self.primary_key().unwrap_or_default();
        let mut order: Vec<usize> = Vec::with_capacity(self.columns.len());

        for column in key
            .iter()
            .filter_map(|column| self.column(&column.name))
            .chain(0..self.columns.len())
        {
            if !order.contains(&column) {
                order.push(column);
            }
        }

        Some(order)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(sql: &str) -> Vec<String> {
        TableStatement::read(sql)
            .columns
            .into_iter()
            .map(|column| column.name)
            .collect()
    }

    fn key_names(key: &[KeyColumn]) -> Vec<&str> {
        key.iter().map(|column| column.name.as_str()).collect()
    }

    #[test]
    fn columns_their_row_id_and_the_keys_with_an_index() {
        let statement = TableStatement::read(
            "CREATE TABLE t (id INTEGER PRIMARY KEY, \"Name\" TEXT UNIQUE, n INT, CONSTRAINT c UNIQUE (n, name))",
        );

        assert_eq!(statement.rowid_alias(), Some(0));
        assert_eq!(
            statement
                .automatic_indexes()
                .into_iter()
                .map(key_names)
                .collect::<Vec<_>>(),
            [vec!["Name"], vec!["n", "name"]]
        );
    }

    #[test]
    fn names_keep_their_case_and_their_spaces() {
        let sql = "CREATE TABLE \"a (b\" (NOM TEXT, \"Nom commune\" TEXT, [Nom voie] TEXT, \"a \"\"b\"\", c\" TEXT DEFAULT ',(', \
                   -- a comment, (not a column\n `primary` INT /* neither, this */)";

        assert_eq!(names(sql), ["NOM", "Nom commune", "Nom voie", "a \"b\", c", "primary"]);
    }

    #[test]
    fn the_row_id_is_an_integer_primary_key_wherever_it_is_written() {
        let alias = |sql: &str| TableStatement::read(sql).rowid_alias();

        assert_eq!(
            alias("CREATE TABLE t (a TEXT, id INTEGER, PRIMARY KEY (id AUTOINCREMENT))"),
            Some(1)
        );
        assert_eq!(alias("CREATE TABLE t (id INTEGER, PRIMARY KEY (id DESC))"), Some(0));
        assert_eq!(alias("CREATE TABLE t (id INTEGER NOT NULL PRIMARY KEY)"), Some(0));
        assert_eq!(alias("CREATE TABLE t (id INTEGER PRIMARY KEY DESC)"), None);
        assert_eq!(alias("CREATE TABLE t (id INT PRIMARY KEY)"), None);
        assert_eq!(alias("CREATE TABLE t (id INTEGER PRIMARY KEY) WITHOUT ROWID"), None);
        assert_eq!(
            alias("CREATE TABLE t (id INTEGER, b INTEGER, PRIMARY KEY (id, b))"),
            None
        );
    }

    #[test]
    fn a_partial_descending_or_collated_index_finds_no_row() {
        let table = TableStatement::read("CREATE TABLE t (z INT, name TEXT COLLATE NOCASE)");
        let finds =
            |sql: &str, column: &str| Index::read(sql).is_some_and(|index| table.finds(&index.columns, &[column]));

        assert!(finds("CREATE INDEX i ON t (z, name)", "Z"));
        assert!(finds("CREATE INDEX i ON t (z COLLATE BINARY ASC)", "z"));
        assert!(!finds("CREATE INDEX i ON t (z) WHERE z > 3", "z"));
        assert!(!finds("CREATE INDEX i ON t (z DESC)", "z"));
        assert!(!finds("CREATE INDEX i ON t (z COLLATE RTRIM)", "z"));
        assert!(!finds("CREATE INDEX i ON t (abs(z))", "z"));
        assert!(!finds("CREATE INDEX i ON t (name)", "name"));
    }

    #[test]
    fn an_entry_of_a_table_without_rowid_starts_with_its_key() {
        let statement = TableStatement::read("CREATE TABLE t (a, b, c, d, PRIMARY KEY (c, a)) WITHOUT ROWID");

        assert_eq!(statement.entry_columns(), Some(vec![2, 0, 1, 3]));
        assert_eq!(TableStatement::read("CREATE TABLE t (a, b)").entry_columns(), None);
    }

    #[test]
    fn a_damaged_statement_has_what_can_be_read_of_it() {
        for sql in [
            "",
            ")(",
            "CREATE TABLE t )(",
            "CREATE TABLE t (",
            "t (\"a",
            "t (constraint",
            "t (primary",
            "t (,)",
        ] {
            let statement = TableStatement::read(sql);

            assert!(statement.columns.len() <= 1, "{sql}");
            assert_eq!(statement.entry_columns(), None);
        }
    }

    #[test]
    fn a_key_on_the_row_id_that_is_also_unique_has_an_index() {
        // As `SQLite` 3.42 numbers them (`PRAGMA index_info(sqlite_autoindex_t_1)`)
        for (sql, expected) in [
            (
                "CREATE TABLE t (id INTEGER PRIMARY KEY UNIQUE, name TEXT UNIQUE)",
                vec!["id", "name"],
            ),
            (
                "CREATE TABLE t (id INTEGER UNIQUE PRIMARY KEY, name TEXT UNIQUE)",
                vec!["id", "name"],
            ),
            (
                "CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT UNIQUE)",
                vec!["name"],
            ),
            (
                "CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT UNIQUE, UNIQUE (id))",
                vec!["name", "id"],
            ),
            (
                "CREATE TABLE t (id TEXT PRIMARY KEY UNIQUE, name TEXT UNIQUE)",
                vec!["id", "name"],
            ),
        ] {
            let statement = TableStatement::read(sql);
            let indexes: Vec<_> = statement.automatic_indexes().into_iter().flat_map(key_names).collect();

            assert_eq!(indexes, expected, "{sql}");
        }
    }
}
