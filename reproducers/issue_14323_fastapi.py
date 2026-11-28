# /// script
# requires-python = ">=3.13"
# dependencies = ["fastapi==0.165.0", "httpx2==2.16.2", "pydantic==2.14.4"]
# ///
"""Run with uv run --python 3.13 reproducers/issue_14323_fastapi.py.

Demonstrates the HTTP behavior discussed in pydantic/pydantic#14323.
"""

from datetime import date, datetime

from fastapi import FastAPI
from fastapi.testclient import TestClient

from pydantic import BaseModel

app = FastAPI()


class CalendarInput(BaseModel):
    """A request with a calendar-date field."""

    day: date


@app.post('/body')
def read_body(payload: CalendarInput) -> CalendarInput:
    """Return the calendar date parsed from the JSON body."""
    return payload


@app.get('/query')
def read_query(day: date) -> CalendarInput:
    """Return the calendar date parsed from the query string."""
    return CalendarInput(day=day)


def main() -> None:
    """Check the same inputs through the JSON and query endpoints."""
    local_midnight = '2024-01-01T00:00:00+01:00'
    same_instant_utc = '2023-12-31T23:00:00Z'
    assert datetime.fromisoformat(local_midnight) == datetime.fromisoformat(same_instant_utc)

    cases = (
        ('2024-01-01', 200),
        (local_midnight, 200),
        (same_instant_utc, 422),
    )
    with TestClient(app) as client:
        for value, expected_status in cases:
            responses = (
                ('POST /body', client.post('/body', json={'day': value})),
                ('GET /query', client.get('/query', params={'day': value})),
            )
            for endpoint, response in responses:
                body = response.json()
                print(f'{endpoint} {value} -> {response.status_code} {body}')  # noqa: T201 - show the HTTP response in the CLI
                assert response.status_code == expected_status
                if expected_status == 200:
                    assert body == {'day': '2024-01-01'}
                else:
                    assert body['detail'][0]['type'] == 'date_from_datetime_inexact'


if __name__ == '__main__':
    main()
