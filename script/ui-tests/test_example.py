"""Shows how a test is written; the scenarios of the app get files of their own.

Elements are named by role and name, as "script/ui-check tree" prints them.
"""


def test_search_everywhere_opens_with_a_click_and_closes_with_escape(app, looks_like):
    app.click('button[name="Search everywhere"]')
    files = app.see('tab[name="Files"]')
    assert not files.selected
    assert app.see('tab[name="All"]').selected

    app.click('tab[name="Files"]')
    app.find('tab[name="Files"]').wait_until(lambda tab: tab is not None and tab.selected)
    looks_like(app.picture("tab_group"), "search-everywhere-tabs")

    app.press("Escape")
    app.see_no('tab[name="Files"]')


def test_a_question_of_the_agent_is_answered_with_a_click(app):
    app.press("Meta+i")
    app.click('window[name="Agents"] button[name="Claude Code"]')
    app.type("Ask me a question")
    app.click('button[name="Start"]')

    app.see('radio_button[name="Celsius"]')
    app.click('radio_button[name="Kelvin"]')
    app.see_no('radio_button[name="Celsius"]')
    # The field for the next message is there again once the agent has finished.
    app.see('button[name="Send"]')
