/**
 * `false` when the browser database `name` does not exist yet. A read asks
 * this first, because `indexedDB.open` would create the database. A browser
 * can freeze a page the user leaves while it still creates one, and then
 * every later page waits for that database. `true` when the browser cannot
 * tell.
 */
export async function databaseExists(name) {
  try {
    return (await indexedDB.databases()).some((db) => db.name === name);
  } catch {
    return true;
  }
}
