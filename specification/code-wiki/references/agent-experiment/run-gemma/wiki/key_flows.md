# Key Flows

## Purpose and Scope
This page describes the primary execution flows within Umwelt-OS, spanning from user authentication to goal achievement.

## Entry Points
- User Login / OAuth flows.
- Creation of new goals and tasks.

## Main Flows

### User Authentication
Users authenticate via password or Google OAuth to establish a session.

### Goal and Task Lifecycle
Users create goals, which can contain tasks. Tasks are updated as progress is made.

## Error Handling
Authentication failures and invalid goal/task transitions are managed through standardized error responses.

## State Changes
Auth state changes from unauthenticated to session-active. Goal/task states transition through various lifecycle stages.