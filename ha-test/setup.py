"""Prepares a new Home Assistant: a user, the MQTT broker and Energy settings.

Runs in the Home Assistant container. Writes an access token for scripts to
/config/token.
"""

import asyncio
from pathlib import Path

from aiohttp import ClientError, ClientSession

URL = "http://127.0.0.1:8123"
USER = "test"
START_TIMEOUT = 120


async def wait_until_started(session: ClientSession) -> None:
    async with asyncio.timeout(START_TIMEOUT):
        while True:
            try:
                async with session.get("/api/onboarding") as response:
                    if response.ok:
                        return
            except ClientError:
                pass
            await asyncio.sleep(0.5)


async def post(session: ClientSession, path: str, token: str = "", **data) -> dict:
    headers = {"Authorization": f"Bearer {token}"} if token else {}
    # The token endpoint accepts only a form.
    body = {"data": data} if path == "/auth/token" else {"json": data}
    async with session.post(path, headers=headers, **body) as response:
        if not response.ok:
            raise RuntimeError(f"{path}: {response.status} {await response.text()}")
        return await response.json()


async def call(socket, number: int, command: str, **data):
    """Runs a WebSocket command and returns its result."""
    await socket.send_json({"id": number, "type": command, **data})
    answer = await socket.receive_json()
    if not answer["success"]:
        raise RuntimeError(f"{command}: {answer['error']}")
    return answer["result"]


async def main() -> None:
    async with ClientSession(URL) as session:
        await wait_until_started(session)

        client = f"{URL}/"
        user = await post(
            session,
            "/api/onboarding/users",
            client_id=client,
            name=USER,
            username=USER,
            password=USER,
            language="en",
        )
        login = await post(
            session,
            "/auth/token",
            client_id=client,
            grant_type="authorization_code",
            code=user["auth_code"],
        )
        token = login["access_token"]
        for step in ["core_config", "analytics"]:
            await post(session, f"/api/onboarding/{step}", token)
        await post(
            session,
            "/api/onboarding/integration",
            token,
            client_id=client,
            redirect_uri=client,
        )

        flows = "/api/config/config_entries/flow"
        flow = await post(session, flows, token, handler="mqtt")
        result = await post(
            session,
            f"{flows}/{flow['flow_id']}",
            token,
            broker="mosquitto",
            port=1883,
            other_settings={"set_client_cert": False, "set_ca_cert": "off"},
        )
        if result["type"] != "create_entry":
            raise RuntimeError(f"MQTT setup failed: {result}")

        async with session.ws_connect("/api/websocket") as socket:
            await socket.receive_json()
            await socket.send_json({"type": "auth", "access_token": token})
            await socket.receive_json()
            script_token = await call(
                socket, 1, "auth/long_lived_access_token", client_name="scripts", lifespan=365
            )
            await call(
                socket,
                2,
                "energy/save_prefs",
                device_consumption=[
                    {
                        "stat_consumption": "sensor.gabinet_energia_zarowek",
                        "stat_rate": "sensor.gabinet_moc_zarowek",
                    }
                ],
            )
        Path("/config/token").write_text(script_token)


asyncio.run(main())
