//! What the router serves, written down as it is built.
//!
//! Every route of the application is registered through [`Routes`]. A route
//! that needs a permission cannot be registered without naming it: naming it
//! is what applies the guard. And the table that is kept along the way is
//! what the interface document is checked against, so a route that is served
//! but not documented, or documented but not served, does not survive its
//! tests.
//!
//! ```ignore
//! Routes::new(state)
//!     .guarded(Method::GET, "/users", VIEW, list)
//!     .written(Method::POST, "/users", "system:user:create", "user", "create", create)
//!     .under("/api/v1")
//! ```

use std::sync::Arc;

use axum::{
    Router,
    handler::Handler,
    http::Method,
    routing::{MethodFilter, MethodRouter},
};

use crate::{audit::middleware::guarded_write, auth::guard::require_permission, state::AppState};

/// One route as it was registered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub method: Method,
    /// As a client writes it, `/api/v1/system/users/{id}`.
    pub path: String,
    /// What lets a request through.
    pub guard: Guard,
}

/// What lets a request through to a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guard {
    /// Anybody.
    Open,
    /// Whoever brings the refresh cookie. The handler asks for that itself,
    /// by taking `RefreshToken`.
    Cookie,
    /// Anybody who is signed in, on an initial password or not.
    SignedIn,
    /// Whoever is signed in, off their initial password, and holds this
    /// permission.
    Permission(&'static str),
}

impl Guard {
    /// The permission the route asks for, when it asks for one.
    pub fn permission(self) -> Option<&'static str> {
        match self {
            Self::Permission(code) => Some(code),
            Self::Open | Self::Cookie | Self::SignedIn => None,
        }
    }
}

/// A router under construction, which remembers what was put into it.
pub struct Routes {
    state: Arc<AppState>,
    router: Router<Arc<AppState>>,
    table: Vec<Route>,
}

impl Routes {
    pub fn new(state: Arc<AppState>) -> Self {
        Self {
            state,
            router: Router::new(),
            table: Vec::new(),
        }
    }

    /// Anybody may call it.
    pub fn open<H, T>(self, method: Method, path: &str, handler: H) -> Self
    where
        H: Handler<T, Arc<AppState>>,
        T: 'static,
    {
        self.registered(method, path, Guard::Open, None, handler)
    }

    /// Whoever brings the refresh cookie may call it. The handler asks for
    /// that itself, by taking `RefreshToken`.
    pub fn cookie<H, T>(self, method: Method, path: &str, handler: H) -> Self
    where
        H: Handler<T, Arc<AppState>>,
        T: 'static,
    {
        self.registered(method, path, Guard::Cookie, None, handler)
    }

    /// Whoever is signed in may call it. The handler asks for that itself, by
    /// taking `SignedIn`.
    pub fn signed_in<H, T>(self, method: Method, path: &str, handler: H) -> Self
    where
        H: Handler<T, Arc<AppState>>,
        T: 'static,
    {
        self.registered(method, path, Guard::SignedIn, None, handler)
    }

    /// Whoever holds `permission` may call it.
    pub fn guarded<H, T>(
        self,
        method: Method,
        path: &str,
        permission: &'static str,
        handler: H,
    ) -> Self
    where
        H: Handler<T, Arc<AppState>>,
        T: 'static,
    {
        self.registered(method, path, Guard::Permission(permission), None, handler)
    }

    /// Whoever holds `permission` may call it, and the call is written down
    /// in the operation log as `module` / `action`.
    pub fn written<H, T>(
        self,
        method: Method,
        path: &str,
        permission: &'static str,
        module: &'static str,
        action: &'static str,
        handler: H,
    ) -> Self
    where
        H: Handler<T, Arc<AppState>>,
        T: 'static,
    {
        self.registered(
            method,
            path,
            Guard::Permission(permission),
            Some((module, action)),
            handler,
        )
    }

    /// All of it under `prefix`: the router nested there, and the table's
    /// paths made full.
    pub fn under(mut self, prefix: &'static str) -> Self {
        self.router = Router::new().nest(prefix, self.router);
        for route in &mut self.table {
            route.path = format!("{prefix}{}", route.path);
        }
        self
    }

    /// Another set of routes, beside these.
    pub fn merge(mut self, other: Self) -> Self {
        self.router = self.router.merge(other.router);
        self.table.extend(other.table);
        self
    }

    /// The routes as they were registered.
    pub fn into_table(self) -> Vec<Route> {
        self.table
    }

    /// The router they make.
    pub fn into_router(self) -> Router<Arc<AppState>> {
        self.router
    }

    /// `handler` behind `guard`, at `method` and `path`.
    fn registered<H, T>(
        mut self,
        method: Method,
        path: &str,
        guard: Guard,
        logged: Option<(&'static str, &'static str)>,
        handler: H,
    ) -> Self
    where
        H: Handler<T, Arc<AppState>>,
        T: 'static,
    {
        // The nine methods there are, each of them routable; the table cannot
        // be asked for another without the router saying so as it is built.
        let methods = MethodRouter::new().on(
            MethodFilter::try_from(method.clone())
                .unwrap_or_else(|_| panic!("`{method}` is not a method a route can be served on")),
            handler,
        );
        let methods = match guard {
            Guard::Permission(code) => match logged {
                Some((module, action)) => guarded_write(&self.state, code, module, action, methods),
                None => require_permission(&self.state, code, methods),
            },
            Guard::Open | Guard::Cookie | Guard::SignedIn => methods,
        };
        self.router = self.router.route(path, methods);
        self.table.push(Route {
            method,
            path: path.to_owned(),
            guard,
        });
        self
    }
}
