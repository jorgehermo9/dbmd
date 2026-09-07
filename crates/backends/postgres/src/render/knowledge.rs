//! Catalog-backed navigation links. SQL bodies are never parsed for dependencies.

use std::collections::BTreeMap;

use dbmd_render::{object_file_name, ObjectRelationship, RenderObject};

use crate::catalog::Catalog;

pub(super) fn enrich(catalog: &Catalog, objects: Vec<RenderObject>) -> Vec<RenderObject> {
    let mut links = BTreeMap::<String, Vec<ObjectRelationship>>::new();
    for table in &catalog.tables {
        let source = path("tables", &table.namespace, &table.name);
        for reference in table
            .constraints
            .iter()
            .filter_map(|constraint| constraint.references.as_ref())
        {
            add(
                &mut links,
                &source,
                "References",
                relation_path(catalog, &reference.namespace, &reference.table),
            );
        }
        for parent in &table.inherits {
            add(
                &mut links,
                &source,
                "Inherits from",
                relation_identity_path(catalog, parent),
            );
        }
        if let Some(parent) = &table.partition_parent {
            add(
                &mut links,
                &source,
                "Partition of",
                relation_identity_path(catalog, parent),
            );
        }
        if let Some(foreign) = &table.foreign {
            add(
                &mut links,
                &source,
                "Uses foreign server",
                Some(path("foreign-servers", "foreign-servers", &foreign.server)),
            );
        }
        if let Some(typed_table) = &table.typed_table {
            add(
                &mut links,
                &source,
                "Uses type",
                type_path(catalog, typed_table),
            );
        }
        for column in &table.columns {
            add(
                &mut links,
                &source,
                "Uses type",
                type_path(catalog, &column.data_type),
            );
        }
        for index in &table.indexes {
            if let Some(method) = catalog
                .access_methods
                .iter()
                .find(|method| method.name == index.method)
            {
                add(
                    &mut links,
                    &source,
                    "Uses access method",
                    Some(owned_path(
                        "access-methods",
                        "access-methods",
                        &method.name,
                        method.extension.as_deref(),
                    )),
                );
            }
            for identity in index
                .terms
                .iter()
                .filter_map(|term| term.operator_class.as_deref())
            {
                if let Some(class) = catalog.operator_classes.iter().find(|class| {
                    class.access_method == index.method
                        && matches_identity(identity, &[&class.namespace, &class.name])
                }) {
                    add(
                        &mut links,
                        &source,
                        "Uses operator class",
                        Some(owned_path(
                            "operator-classes",
                            &class.namespace,
                            &format!("{}.{}", class.access_method, class.name),
                            class.extension.as_deref(),
                        )),
                    );
                }
            }
        }
    }
    for trigger in &catalog.triggers {
        let source = path(
            "triggers",
            &trigger.namespace,
            &format!("{}.{}", trigger.target, trigger.name),
        );
        add(
            &mut links,
            &source,
            "Triggered on",
            relation_path(catalog, &trigger.target_namespace, &trigger.target),
        );
        add(
            &mut links,
            &source,
            "Calls",
            function_path(catalog, &trigger.function),
        );
        if let Some(constraint) = &trigger.constraint {
            if let Some(target) = &constraint.referenced_table {
                add(
                    &mut links,
                    &source,
                    "References",
                    relation_identity_path(catalog, target),
                );
            }
        }
    }
    for sequence in &catalog.sequences {
        let source = path("sequences", &sequence.namespace, &sequence.name);
        if let Some(owner) = &sequence.owned_by {
            for table in &catalog.tables {
                if table.columns.iter().any(|column| {
                    matches_identity(owner, &[&table.namespace, &table.name, &column.name])
                }) {
                    add(
                        &mut links,
                        &source,
                        "Owned by",
                        relation_path(catalog, &table.namespace, &table.name),
                    );
                }
            }
        }
    }
    for function in &catalog.functions {
        let source = path(
            "functions",
            &function.namespace,
            &format!("{}{}", function.name, function.signature),
        );
        add(
            &mut links,
            &source,
            "Uses language",
            Some(path("languages", "languages", &function.language)),
        );
        add(
            &mut links,
            &source,
            "Returns type",
            type_path(catalog, &function.return_type),
        );
        if let Some(support) = &function.support_function {
            add(
                &mut links,
                &source,
                "Uses support function",
                function_path(catalog, support),
            );
        }
    }
    for rule in &catalog.rules {
        let source = path(
            "rules",
            &rule.namespace,
            &format!("{}.{}", rule.target, rule.name),
        );
        add(
            &mut links,
            &source,
            "Rewrites",
            relation_path(catalog, &rule.namespace, &rule.target),
        );
    }
    for trigger in &catalog.event_triggers {
        let source = path("event-triggers", "event-trigger", &trigger.name);
        add(
            &mut links,
            &source,
            "Calls",
            function_path(catalog, &trigger.function),
        );
    }
    for wrapper in &catalog.foreign_data_wrappers {
        let source = path(
            "foreign-data-wrappers",
            "foreign-data-wrappers",
            &wrapper.name,
        );
        for function in [&wrapper.handler, &wrapper.validator].into_iter().flatten() {
            add(
                &mut links,
                &source,
                "Uses support function",
                function_path(catalog, function),
            );
        }
    }
    for server in &catalog.foreign_servers {
        let source = path("foreign-servers", "foreign-servers", &server.name);
        add(
            &mut links,
            &source,
            "Uses foreign-data wrapper",
            Some(path(
                "foreign-data-wrappers",
                "foreign-data-wrappers",
                &server.wrapper,
            )),
        );
    }
    for mapping in &catalog.user_mappings {
        let source = path("user-mappings", &mapping.server, &mapping.user);
        add(
            &mut links,
            &source,
            "Maps to server",
            Some(path("foreign-servers", "foreign-servers", &mapping.server)),
        );
        add(
            &mut links,
            &source,
            "Maps role",
            Some(path("roles", "role", &mapping.user)),
        );
    }
    for publication in &catalog.publications {
        let source = path("publications", "publications", &publication.name);
        for table in &publication.tables {
            add(
                &mut links,
                &source,
                "Publishes",
                relation_path(catalog, &table.namespace, &table.name),
            );
        }
    }
    for dictionary in &catalog.text_search_dictionaries {
        let source = path(
            "text-search-dictionaries",
            &dictionary.namespace,
            &dictionary.name,
        );
        let target = catalog.text_search_templates.iter().find(|template| {
            matches_identity(&dictionary.template, &[&template.namespace, &template.name])
        });
        add(
            &mut links,
            &source,
            "Uses template",
            target.map(|template| {
                owned_path(
                    "text-search-templates",
                    &template.namespace,
                    &template.name,
                    template.extension.as_deref(),
                )
            }),
        );
    }
    for configuration in &catalog.text_search_configurations {
        let source = path(
            "text-search-configurations",
            &configuration.namespace,
            &configuration.name,
        );
        let parser = catalog.text_search_parsers.iter().find(|parser| {
            matches_identity(&configuration.parser, &[&parser.namespace, &parser.name])
        });
        add(
            &mut links,
            &source,
            "Uses parser",
            parser.map(|parser| {
                owned_path(
                    "text-search-parsers",
                    &parser.namespace,
                    &parser.name,
                    parser.extension.as_deref(),
                )
            }),
        );
        for identity in configuration
            .mappings
            .iter()
            .flat_map(|mapping| &mapping.dictionaries)
        {
            let target = catalog.text_search_dictionaries.iter().find(|dictionary| {
                matches_identity(identity, &[&dictionary.namespace, &dictionary.name])
            });
            add(
                &mut links,
                &source,
                "Uses dictionary",
                target.map(|dictionary| {
                    owned_path(
                        "text-search-dictionaries",
                        &dictionary.namespace,
                        &dictionary.name,
                        dictionary.extension.as_deref(),
                    )
                }),
            );
        }
    }
    for extension in &catalog.extensions {
        let source = path("extensions", "extensions", &extension.name);
        for configuration in &extension.configuration {
            let target = relation_identity_path(catalog, &configuration.relation);
            if target.as_deref() != Some(source.as_str()) {
                add(&mut links, &source, "Configures", target);
            }
        }
    }
    objects
        .into_iter()
        .map(|object| {
            let mut relationships = links.remove(object.relative_path()).unwrap_or_default();
            relationships.sort_by(|left, right| {
                (left.relation, &left.target).cmp(&(right.relation, &right.target))
            });
            relationships.dedup_by(|left, right| {
                left.relation == right.relation && left.target == right.target
            });
            object.with_relationships(relationships)
        })
        .collect()
}

fn add(
    links: &mut BTreeMap<String, Vec<ObjectRelationship>>,
    source: &str,
    relation: &'static str,
    target: Option<String>,
) {
    if let Some(target) = target {
        links
            .entry(source.to_string())
            .or_default()
            .push(ObjectRelationship::new(relation, target));
    }
}

fn path(family: &str, namespace: &str, name: &str) -> String {
    format!("{family}/{}", object_file_name(namespace, name))
}

fn owned_path(family: &str, namespace: &str, name: &str, extension: Option<&str>) -> String {
    extension.map_or_else(
        || path(family, namespace, name),
        |extension| path("extensions", "extensions", extension),
    )
}

fn relation_path(catalog: &Catalog, namespace: &str, name: &str) -> Option<String> {
    catalog
        .tables
        .iter()
        .find(|table| table.namespace == namespace && table.name == name)
        .map(|table| owned_path("tables", namespace, name, table.extension.as_deref()))
        .or_else(|| {
            catalog
                .views
                .iter()
                .find(|view| view.namespace == namespace && view.name == name)
                .map(|view| owned_path("views", namespace, name, view.extension.as_deref()))
        })
}

fn relation_identity_path(catalog: &Catalog, identity: &str) -> Option<String> {
    catalog
        .tables
        .iter()
        .find(|table| matches_identity(identity, &[&table.namespace, &table.name]))
        .map(|table| {
            owned_path(
                "tables",
                &table.namespace,
                &table.name,
                table.extension.as_deref(),
            )
        })
        .or_else(|| {
            catalog
                .views
                .iter()
                .find(|view| matches_identity(identity, &[&view.namespace, &view.name]))
                .map(|view| {
                    owned_path(
                        "views",
                        &view.namespace,
                        &view.name,
                        view.extension.as_deref(),
                    )
                })
        })
}

fn function_path(catalog: &Catalog, identity: &str) -> Option<String> {
    catalog
        .functions
        .iter()
        .find(|function| {
            identity
                .strip_suffix(&function.signature)
                .is_some_and(|name| matches_identity(name, &[&function.namespace, &function.name]))
        })
        .map(|function| {
            owned_path(
                "functions",
                &function.namespace,
                &format!("{}{}", function.name, function.signature),
                function.extension.as_deref(),
            )
        })
}

fn type_path(catalog: &Catalog, identity: &str) -> Option<String> {
    macro_rules! find_type {
        ($field:ident, $family:literal) => {
            if let Some(value) = catalog
                .$field
                .iter()
                .find(|value| matches_identity(identity, &[&value.namespace, &value.name]))
            {
                return Some(owned_path(
                    $family,
                    &value.namespace,
                    &value.name,
                    value.extension.as_deref(),
                ));
            }
        };
    }
    find_type!(enums, "enums");
    find_type!(composite_types, "composite-types");
    find_type!(domains, "domains");
    find_type!(base_types, "base-types");
    find_type!(range_types, "range-types");
    None
}

/// Compare known identifier components with a server-formatted address without
/// splitting SQL or interpreting dots inside quoted identifiers.
fn matches_identity(identity: &str, components: &[&str]) -> bool {
    let mut variants = vec![String::new()];
    for component in components {
        let quoted = format!("\"{}\"", component.replace('"', "\"\""));
        let bare = component.bytes().enumerate().all(|(index, byte)| {
            byte.is_ascii_lowercase() || byte == b'_' || (index > 0 && byte.is_ascii_digit())
        });
        variants = variants
            .into_iter()
            .flat_map(|prefix| {
                let separator = if prefix.is_empty() { "" } else { "." };
                let mut alternatives = vec![format!("{prefix}{separator}{quoted}")];
                if bare {
                    alternatives.push(format!("{prefix}{separator}{component}"));
                }
                alternatives
            })
            .collect();
    }
    variants.iter().any(|variant| variant == identity)
}

#[cfg(test)]
mod tests {
    use super::matches_identity;

    #[test]
    fn server_identity_comparison_preserves_quoted_identifier_boundaries() {
        assert!(matches_identity("public.users", &["public", "users"]));
        assert!(matches_identity("public.\"order\"", &["public", "order"]));
        assert!(matches_identity(
            "\"data.space\".\"User\"\"Name\"",
            &["data.space", "User\"Name"]
        ));
        assert!(!matches_identity(
            "data.space.users",
            &["data.space", "users"]
        ));
        assert!(!matches_identity(
            "public.users_extra",
            &["public", "users"]
        ));
    }
}
