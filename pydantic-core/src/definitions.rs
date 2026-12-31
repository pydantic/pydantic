/// Definition / reference management
/// Our definitions system is very similar to json schema's: there's ref strings and a definitions section
/// Unlike json schema we let you put definitions inline, not just in a single '#/$defs/' block or similar.
/// We use DefinitionsBuilder to collect the references / definitions into a single vector
/// and then get a definition from a reference using an integer id (just for performance of not using a HashMap)
use std::{
    borrow::Borrow,
    fmt::Debug,
    sync::{
        Arc, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

use pyo3::{PyTraverseError, PyVisit, prelude::*, types::PyDict};

use ahash::AHashMap;

use crate::{build_tools::py_schema_err, py_gc::PyGcTraverse};

/// Definitions are validators and serializers that are
/// shared by reference.
/// They come into play whenever there is recursion, e.g.
/// if you have validators A -> B -> A then A will be shared
/// by reference so that the SchemaValidator itself can own it.
/// These primarily get used by DefinitionRefValidator and DefinitionRefSerializer,
/// other validators / serializers primarily pass them around without interacting with them.
/// They get indexed by a ReferenceId, which are integer identifiers
/// that are handed out and managed by DefinitionsBuilder when the Schema{Validator,Serializer}
/// gets build.
///
/// A definition is built once per config it is referenced with (see `DefinitionsBuilder::get_definition()`),
/// so there may be more than one item per reference.
pub struct Definitions<T>(Vec<Definition<T>>);

struct Definition<T> {
    value: Arc<OnceLock<T>>,
    name: Arc<LazyName>,
}

impl<T> Definition<T> {
    fn new() -> Self {
        Self {
            value: Arc::new(OnceLock::new()),
            name: Arc::new(LazyName::new()),
        }
    }

    fn as_ref(&self, reference: Arc<String>) -> DefinitionRef<T> {
        DefinitionRef {
            reference,
            value: Arc::downgrade(&self.value),
            name: self.name.clone(),
        }
    }
}

/// Reference to a definition.
pub struct DefinitionRef<T> {
    reference: Arc<String>,
    // We use a weak reference to the definition to avoid a reference cycle
    // when recursive definitions are used.
    value: Weak<OnceLock<T>>,
    name: Arc<LazyName>,
}

// DefinitionRef can always be cloned (#[derive(Clone)] would require T: Clone)
impl<T> Clone for DefinitionRef<T> {
    fn clone(&self) -> Self {
        Self {
            reference: self.reference.clone(),
            value: self.value.clone(),
            name: self.name.clone(),
        }
    }
}

impl<T> DefinitionRef<T> {
    pub fn id(&self) -> usize {
        Weak::as_ptr(&self.value) as usize
    }

    pub fn get_or_init_name(&self, init: impl FnOnce(&T) -> String) -> &str {
        let Some(definition) = self.value.upgrade() else {
            return "...";
        };
        match definition.get() {
            Some(value) => self.name.get_or_init(|| init(value)),
            None => "...",
        }
    }

    pub fn read<R>(&self, f: impl FnOnce(Option<&T>) -> R) -> R {
        f(self.value.upgrade().as_ref().and_then(|value| value.get()))
    }
}

impl<T: Debug> Debug for DefinitionRef<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // To avoid possible infinite recursion from recursive definitions,
        // a DefinitionRef just displays debug as its name
        self.name.fmt(f)
    }
}

impl<T: Debug> Debug for Definitions<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Formatted as a list for backwards compatibility; in principle
        // this could be formatted as a map. Maybe change in a future
        // minor release of pydantic.
        write!(f, "[")?;
        let mut first = true;
        for def in &self.0 {
            write!(f, "{sep}{def:?}", sep = if first { "" } else { ", " })?;
            first = false;
        }
        write!(f, "]")?;
        Ok(())
    }
}

impl<T: Debug> Debug for Definition<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.value.get() {
            Some(value) => value.fmt(f),
            None => "...".fmt(f),
        }
    }
}

impl<T: PyGcTraverse> PyGcTraverse for Definitions<T> {
    fn py_gc_traverse(&self, visit: &PyVisit<'_>) -> Result<(), PyTraverseError> {
        for value in &self.0 {
            if let Some(value) = value.value.get() {
                value.py_gc_traverse(visit)?;
            }
        }
        Ok(())
    }
}

/// Function used to build the validator or serializer of a definition.
pub type BuildDefinition<T> =
    fn(&Bound<'_, PyDict>, Option<&Bound<'_, PyDict>>, &mut DefinitionsBuilder<T>) -> PyResult<T>;

/// Function returning the config that a schema is built with, given the config of its parent.
pub type ResolveConfig =
    for<'py> fn(&Bound<'py, PyDict>, Option<&Bound<'py, PyDict>>) -> PyResult<Option<Bound<'py, PyDict>>>;

/// The schema of a definition, and what was built from it.
struct DefinitionEntry<T> {
    /// `None` until the `'definitions'` schema providing this definition is built.
    schema: Option<Py<PyDict>>,
    /// The definition, built for each config it is referenced with. Keys are obtained with [`config_key()`].
    config_variants: AHashMap<usize, DefinitionConfigVariant<T>>,
}

/// A definition as built with a specific config.
struct DefinitionConfigVariant<T> {
    /// The config must be kept alive for as long as its address is used as a key,
    /// otherwise the address could be reused by another object.
    config: Option<Py<PyDict>>,
    definition: Definition<T>,
}

/// The key of a config in [`DefinitionEntry::config_variants`]: the address of the config, or `0` if there is none.
///
/// Today configs are compared by identity for simplicity. If two configs come from different objects
/// (in practice this is really rare for genuine use cases), it results in definitions being built more than once,
/// which is fine.
fn config_key(config: Option<&Bound<'_, PyDict>>) -> usize {
    config.map_or(0, |config| config.as_ptr() as usize)
}

pub struct DefinitionsBuilder<T> {
    definitions: AHashMap<Arc<String>, DefinitionEntry<T>>,
    /// The definitions (reference and key of the config variant) that were referenced and remain to be built.
    pending: Vec<(Arc<String>, usize)>,
    use_prebuilt: bool,
    build_definition: BuildDefinition<T>,
    resolve_config: ResolveConfig,
}

impl<T: std::fmt::Debug> DefinitionsBuilder<T> {
    pub fn new(use_prebuilt: bool, build_definition: BuildDefinition<T>, resolve_config: ResolveConfig) -> Self {
        Self {
            definitions: AHashMap::new(),
            pending: Vec::new(),
            use_prebuilt,
            build_definition,
            resolve_config,
        }
    }

    /// Whether prebuilt validators/serializers should be used
    pub fn use_prebuilt(&self) -> bool {
        self.use_prebuilt
    }

    /// Get the definition for the given reference string, as built with the given config.
    ///
    /// The config is the one that applies where the reference is used. A schema that is referenced
    /// must behave the same way as if it was inlined in place of the reference, so a definition is built
    /// once per config it is referenced with, instead of once with the config of the `'definitions'` schema.
    ///
    /// The definition isn't built here but in `finish()`. Building it right away would nest the build of
    /// every definition inside the build of the one referencing it, and overflow the stack with long chains
    /// of definitions.
    pub fn get_definition(
        &mut self,
        py: Python<'_>,
        reference: &str,
        config: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<DefinitionRef<T>> {
        // We either need a String copy or two hashmap lookups
        // Neither is better than the other
        // We opted for the easier outward facing API
        let reference = Arc::new(reference.to_string());
        let entry = self
            .definitions
            .entry(reference.clone())
            .or_insert_with(|| DefinitionEntry {
                schema: None,
                config_variants: AHashMap::new(),
            });
        let schema = entry.schema.as_ref().map(|schema| schema.bind(py).clone());

        // The key is the config the definition ends up being built with. In particular, a model, a dataclass
        // or a typed dict uses the config from its schema, so it is built once no matter the configs it is
        // referenced with. If the schema isn't known yet, the given config is used: at worst the definition
        // is built more than once.
        let config = match &schema {
            Some(schema) => (self.resolve_config)(schema, config)?,
            None => config.cloned(),
        };
        let config = config.as_ref();

        let key = config_key(config);
        if let Some(variant) = entry.config_variants.get(&key) {
            return Ok(variant.definition.as_ref(reference));
        }

        let definition = Definition::new();
        let definition_ref = definition.as_ref(reference.clone());
        entry.config_variants.insert(
            key,
            DefinitionConfigVariant {
                config: config.map(|config| config.clone().unbind()),
                definition,
            },
        );
        self.pending.push((reference, key));

        Ok(definition_ref)
    }

    /// Add the schema of a definition, which is built if referenced (see `get_definition()`).
    pub fn add_definition_schema(&mut self, reference: String, schema: &Bound<'_, PyDict>) -> PyResult<()> {
        let reference = Arc::new(reference);
        let entry = self
            .definitions
            .entry(reference.clone())
            .or_insert_with(|| DefinitionEntry {
                schema: None,
                config_variants: AHashMap::new(),
            });
        match &entry.schema {
            // A definition containing a `'definitions'` schema registers it every time it is built:
            Some(existing) if existing.is(schema) => Ok(()),
            Some(_) => py_schema_err!("Duplicate ref: `{reference}`"),
            None => {
                entry.schema = Some(schema.clone().unbind());
                Ok(())
            }
        }
    }

    /// Build the definitions that were referenced, and consume this builder into them.
    pub fn finish(mut self, py: Python<'_>) -> PyResult<Definitions<T>> {
        // Definitions referenced before their schema is known. The schema may be provided by a `'definitions'`
        // schema inside another definition, which is only known once that definition is built.
        let mut missing_schema = Vec::new();

        loop {
            let Some((reference, key)) = self.pending.pop() else {
                // Retry the ones that got their schema in the meantime:
                let (known, missing): (Vec<_>, Vec<_>) = missing_schema
                    .into_iter()
                    .partition(|(reference, _)| self.definitions[reference].schema.is_some());
                missing_schema = missing;
                if known.is_empty() {
                    break;
                }
                self.pending = known;
                continue;
            };

            let entry = &self.definitions[&reference];
            let Some(schema) = &entry.schema else {
                missing_schema.push((reference, key));
                continue;
            };
            let schema = schema.bind(py).clone();
            let variant = &entry.config_variants[&key];
            let config = variant.config.as_ref().map(|config| config.bind(py).clone());
            let value = variant.definition.value.clone();

            // Building a definition may add new pending ones:
            let _ = value.set((self.build_definition)(&schema, config.as_ref(), &mut self)?);
        }

        if let Some((reference, _)) = missing_schema.first() {
            return py_schema_err!("Definitions error: definition `{reference}` was never filled");
        }

        Ok(Definitions(
            self.definitions
                .into_values()
                .flat_map(|entry| entry.config_variants.into_values())
                .map(|variant| variant.definition)
                .collect(),
        ))
    }
}

/// Because definitions can create recursive structures, we often need to be able to populate
/// values lazily from these structures in a way that avoids infinite recursion. This structure
/// avoids infinite recursion by returning a default value when a recursion loop is detected.
pub(crate) struct RecursionSafeCache<T> {
    cache: OnceLock<T>,
    in_recursion: AtomicBool,
}

impl<T: Clone> Clone for RecursionSafeCache<T> {
    fn clone(&self) -> Self {
        Self {
            cache: self.cache.clone(),
            in_recursion: AtomicBool::new(false),
        }
    }
}

impl<T> RecursionSafeCache<T> {
    /// Creates a new RecursionSafeCache
    pub(crate) fn new() -> Self {
        Self {
            cache: OnceLock::new(),
            in_recursion: AtomicBool::new(false),
        }
    }

    /// Gets or initialized the cached value, returning the default in the case of recursion loops
    pub(crate) fn get_or_init<D: ?Sized>(&self, init: impl FnOnce() -> T, recursive_default: &'static D) -> &D
    where
        T: Borrow<D>,
    {
        if let Some(cached) = self.cache.get() {
            return cached.borrow();
        }

        if self
            .in_recursion
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return recursive_default;
        }
        let result = self.cache.get_or_init(init).borrow();
        self.in_recursion.store(false, Ordering::SeqCst);
        result
    }

    /// Gets the value, if it is set
    fn get(&self) -> Option<&T> {
        self.cache.get()
    }
}

#[derive(Clone)]
struct LazyName(RecursionSafeCache<String>);

impl LazyName {
    fn new() -> Self {
        Self(RecursionSafeCache::new())
    }

    /// Gets the validator name, returning the default in the case of recursion loops
    fn get_or_init(&self, init: impl FnOnce() -> String) -> &str {
        self.0.get_or_init(init, "...")
    }
}

impl Debug for LazyName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.get().map_or("...", String::as_str).fmt(f)
    }
}
