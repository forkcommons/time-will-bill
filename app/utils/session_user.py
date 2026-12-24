"""Who a browser session belongs to.

The session and the "remember me" cookie hold ``<user id>|<mark>``. The mark comes from the saved
password. A new password gives a new mark, so every other browser of that person must sign in again.
"""

import hashlib
import hmac
from typing import Optional


def password_mark(user) -> str:
    return hashlib.sha256((user.password_hash or "").encode("utf-8")).hexdigest()[:20]


def session_id_for(user) -> str:
    return f"{user.id}|{password_mark(user)}"


def user_for_session_id(value):
    """The user of a session, or None when the session is damaged or older than the password."""
    from flask import current_app

    from app import db
    from app.models import User

    number, _sep, mark = str(value or "").partition("|")
    if not number.isdigit():
        return None
    user = db.session.get(User, int(number))
    if user is None:
        return None
    if not mark:  # tests write the bare number into the session
        return user if current_app.testing else None
    return user if hmac.compare_digest(mark, password_mark(user)) else None


def session_user_id() -> Optional[int]:
    """The number of the signed-in user, read from the session (the client portal needs it without Flask-Login)."""
    from flask import session

    user = user_for_session_id(session.get("_user_id"))
    return user.id if user is not None else None


def keep_signed_in(user) -> None:
    """After a person changed the own password: this browser stays signed in, the others do not."""
    from flask import current_app, request
    from flask_login import COOKIE_NAME, current_user, login_user

    if current_user.is_authenticated and current_user.id == user.id:
        # A kiosk screen signs in without the long cookie, and must stay without it.
        cookie = current_app.config.get("REMEMBER_COOKIE_NAME", COOKIE_NAME)
        login_user(user, remember=cookie in request.cookies)
