//! Process entry points behind the command line: `serve`, `migrate`,
//! `import-ecdict` and `openapi`.

use std::path::PathBuf;

use anyhow::Context;

use crate::{config::Config, infra, observability, routes, vocab};

const USAGE: &str = "用法：
  estudy-backend              启动 HTTP 服务（默认）
  estudy-backend serve        同上
  estudy-backend migrate      执行尚未应用的数据库迁移
                                --database NAME  指定目标库（默认取配置里的迁移库）
  estudy-backend import-ecdict --file <ecdict.csv>
                                从 ECDICT 导入词库，重建九本内置词典；可以重复执行
                                --database NAME  指定目标库（默认取配置里的业务库）
  estudy-backend openapi      把接口文档打印成 JSON（不读配置，不连数据库）
  estudy-backend help         显示本说明";

pub fn run(args: &[String]) -> anyhow::Result<()> {
    let command = Command::parse(args)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(command.execute())
}

#[derive(Debug)]
enum Command {
    Serve,
    Migrate {
        database: Option<String>,
    },
    /// Bring ECDICT's words into the pool and build the built-in dictionaries.
    ImportEcdict {
        file: PathBuf,
        database: Option<String>,
    },
    Openapi,
    Help,
}

impl Command {
    fn parse(args: &[String]) -> anyhow::Result<Self> {
        match args {
            [] => Ok(Self::Serve),
            [command] if command == "serve" => Ok(Self::Serve),
            // Needs no configuration, so it takes none: `make openapi` runs it
            // wherever the repository is.
            [command] if command == "openapi" => Ok(Self::Openapi),
            [command] if matches!(command.as_str(), "help" | "--help" | "-h") => Ok(Self::Help),
            [command, rest @ ..] if command == "migrate" => {
                let mut database = None;
                let mut rest = rest.iter();
                while let Some(arg) = rest.next() {
                    match arg.as_str() {
                        "--database" => {
                            database =
                                Some(rest.next().context("--database 后面要跟一个库名")?.clone())
                        }
                        other => anyhow::bail!("migrate 不认识的参数：{other}\n{USAGE}"),
                    }
                }
                Ok(Self::Migrate { database })
            }
            [command, rest @ ..] if command == "import-ecdict" => {
                let mut file = None;
                let mut database = None;
                let mut rest = rest.iter();
                while let Some(arg) = rest.next() {
                    match arg.as_str() {
                        "--file" => {
                            file = Some(PathBuf::from(
                                rest.next()
                                    .context("--file 后面要跟 ecdict.csv 的路径")?
                                    .as_str(),
                            ));
                        }
                        "--database" => {
                            database =
                                Some(rest.next().context("--database 后面要跟一个库名")?.clone())
                        }
                        other => anyhow::bail!("import-ecdict 不认识的参数：{other}\n{USAGE}"),
                    }
                }
                let file = file.with_context(|| {
                    format!("import-ecdict 要用 --file 指定 ecdict.csv 的路径\n{USAGE}")
                })?;
                Ok(Self::ImportEcdict { file, database })
            }
            _ => anyhow::bail!("不认识的命令：{}\n{USAGE}", args.join(" ")),
        }
    }

    async fn execute(self) -> anyhow::Result<()> {
        match self {
            Self::Help => {
                println!("{USAGE}");
                Ok(())
            }
            Self::Serve => crate::routes::serve().await,
            Self::Openapi => {
                // To stdout only: `make openapi` redirects it into the
                // repository, and nothing else may share the stream.
                print!("{}", routes::docs::snapshot());
                Ok(())
            }
            Self::Migrate { database } => {
                let mut config = Config::load().context("读取配置失败")?;
                if let Some(name) = database {
                    config.migration.name = name;
                }
                let _observability = observability::init(&config)?;
                let target = config.migration.describe();
                tracing::info!(target = %target, "开始执行数据库迁移");
                let applied = infra::migrate::run(&config).await?;
                if applied == 0 {
                    tracing::info!("数据库迁移已是最新");
                } else {
                    tracing::info!(applied, "数据库迁移完成");
                }
                Ok(())
            }
            Self::ImportEcdict { file, database } => {
                // The runtime account, which can only read and write rows: the
                // import changes no schema. So the database has to be at this
                // binary's schema already, and is asked before anything is read.
                let mut config = Config::load().context("读取配置失败")?;
                if let Some(name) = database {
                    config.database.name = name;
                }
                let _observability = observability::init(&config)?;
                let target = config.database.describe();
                let pool = infra::db::connect(&config.database)
                    .await
                    .map_err(|error| anyhow::anyhow!("连不上数据库 {target}：{error}"))?;
                if let Err(state) = infra::migrate::verify(&pool, &infra::migrate::MIGRATOR).await {
                    anyhow::bail!("{state}");
                }
                tracing::info!(target = %target, file = %file.display(), "开始导入 ECDICT 词库");
                let summary = vocab::import::import_file(&pool, &file).await?;
                println!(
                    "词库：导入 {} 个词，跳过 {} 行（列数不对，或者没有词）",
                    summary.words, summary.skipped
                );
                for (name, count) in &summary.per_dictionary {
                    println!("{name}：{count} 个词");
                }
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| (*arg).to_owned()).collect()
    }

    #[test]
    fn the_import_names_its_file_and_may_name_a_database() {
        let command = Command::parse(&words(&["import-ecdict", "--file", "/data/ecdict.csv"]))
            .expect("the file is all it needs");
        match command {
            Command::ImportEcdict { file, database } => {
                assert_eq!(file, PathBuf::from("/data/ecdict.csv"));
                assert_eq!(database, None);
            }
            other => panic!("something else was read: {other:?}"),
        }

        let command = Command::parse(&words(&[
            "import-ecdict",
            "--database",
            "estudy_test",
            "--file",
            "ecdict.csv",
        ]))
        .expect("a database may be named before the file");
        match command {
            Command::ImportEcdict { file, database } => {
                assert_eq!(file, PathBuf::from("ecdict.csv"));
                assert_eq!(database.as_deref(), Some("estudy_test"));
            }
            other => panic!("something else was read: {other:?}"),
        }
    }

    #[test]
    fn the_import_without_a_file_says_how_to_give_one() {
        let error = Command::parse(&words(&["import-ecdict"]))
            .expect_err("nothing to import")
            .to_string();
        assert!(error.contains("--file"), "{error}");
        for args in [
            vec!["import-ecdict", "--file"],
            vec!["import-ecdict", "--file", "ecdict.csv", "--database"],
            vec!["import-ecdict", "--file", "ecdict.csv", "--suddenly"],
        ] {
            assert!(Command::parse(&words(&args)).is_err(), "{args:?} was taken");
        }
    }

    #[test]
    fn the_usage_tells_of_the_import() {
        assert!(USAGE.contains("import-ecdict --file"), "{USAGE}");
    }
}
