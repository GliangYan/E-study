//! The nine built-in dictionaries: which tag of ECDICT makes each one, and
//! what it is called.
//!
//! The import ([`super::import`]) finds the rows that carry a dictionary's
//! `key` and puts them in it. A built-in dictionary is the same for everybody
//! and cannot be changed; what a user changes is which of them they study.

/// A dictionary every user is shown, made of the rows of ECDICT that carry
/// `key` among their tags.
pub struct BuiltIn {
    pub key: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// The group of the catalogue it sits in.
    pub category: &'static str,
}

/// `oxford` is not a tag in ECDICT's `tag` column: a word belongs to that
/// dictionary when its `oxford` column is `1`.
pub const OXFORD: &str = "oxford";

/// Every built-in dictionary, in the order the catalogue shows them and in
/// the order a row's tags are kept.
pub const BUILT_INS: &[BuiltIn] = &[
    BuiltIn {
        key: "zk",
        name: "中考词汇",
        description: "初中英语要掌握的词",
        category: "中学",
    },
    BuiltIn {
        key: "gk",
        name: "高考词汇",
        description: "高中英语要掌握的词",
        category: "中学",
    },
    BuiltIn {
        key: "cet4",
        name: "大学英语四级",
        description: "大学英语四级考试大纲里的词",
        category: "大学",
    },
    BuiltIn {
        key: "cet6",
        name: "大学英语六级",
        description: "大学英语六级考试大纲里的词",
        category: "大学",
    },
    BuiltIn {
        key: "ky",
        name: "考研英语",
        description: "考研英语大纲里的词",
        category: "考研",
    },
    BuiltIn {
        key: "toefl",
        name: "托福词汇",
        description: "托福考试里常见的词",
        category: "出国考试",
    },
    BuiltIn {
        key: "ielts",
        name: "雅思词汇",
        description: "雅思考试里常见的词",
        category: "出国考试",
    },
    BuiltIn {
        key: "gre",
        name: "GRE 词汇",
        description: "GRE 考试的核心词，难词较多",
        category: "出国考试",
    },
    BuiltIn {
        key: OXFORD,
        name: "牛津 3000 核心词",
        description: "牛津 3000：英语里最该先学会的词",
        category: "常用",
    },
];
