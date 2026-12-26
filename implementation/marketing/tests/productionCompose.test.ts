import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'

const read = (name: string) => readFileSync(new URL(`../../${name}`, import.meta.url), 'utf8')
/** Settings only: whole-line comments and blank lines may differ between the two files. */
const settings = (text: string) =>
  text.split('\n').filter((line) => line.trim() && !line.trim().startsWith('#')).join('\n')

const bundled = settings(read('docker-compose.prod.yml'))
const external = settings(read('docker-compose.prod-external-db.yml'))

/** Replaces text that must occur exactly once, so a silent no-op cannot pass. */
const swap = (text: string, from: string, to: string) => {
  assert.equal(text.split(from).length, 2, `expected exactly one: ${from}`)
  return text.replace(from, () => to)
}

test('the two production Compose files differ only in the database', () => {
  let expected = bundled
  const service = /^ {2}db:\n(?: {4,}.*\n)+/m.exec(expected)?.[0]
  assert.ok(service, 'docker-compose.prod.yml has a db service')
  expected = swap(expected, service, '')
  expected = swap(expected, '    depends_on:\n      db: { condition: service_healthy }\n  api:', '  api:')
  expected = swap(expected, '      db: { condition: service_healthy }\n', '')
  expected = swap(expected, '  selahcue-pgdata:\n', '')
  expected = swap(expected, '  SQL_HOST: db\n', '  SQL_HOST: ${SQL_HOST:?set SQL_HOST}\n')
  expected = swap(expected, '  SQL_PORT: "5432"\n', '  SQL_PORT: ${SQL_PORT:?set SQL_PORT}\n')
  expected = swap(expected, '${SQL_DATABASE:-selahcue}', '${SQL_DATABASE:?set SQL_DATABASE}')
  expected = swap(expected, '${SQL_USER:-selahcue}', '${SQL_USER:?set SQL_USER}')
  const password = '  SQL_PASSWORD: ${SQL_PASSWORD:?set SQL_PASSWORD}\n'
  expected = swap(expected, password, `${password}  PGSSLMODE: require\n  PGCHANNELBINDING: require\n  PGCONNECT_TIMEOUT: "10"\n`)
  assert.equal(external, expected)
})

test('the external database file requires TLS and cannot be weakened from Coolify', () => {
  assert.deepEqual(external.match(/^.*PGSSL.*$/gm), ['  PGSSLMODE: require'])
  assert.deepEqual(external.match(/^.*PGCHANNEL.*$/gm), ['  PGCHANNELBINDING: require'])
  assert.doesNotMatch(external, /sslmode|channel_binding/)
})
